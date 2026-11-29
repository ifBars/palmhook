"""Emulate each profiled Xbox 1.0.2.1 native wrapper and compare its argument
reads and result writes with the layouts `crates/palmhook/src/scarlett.rs` encodes.

The executable is mapped read-only into a Unicorn x86-64 emulator at its
preferred base. Each wrapper runs from its entry with a context pointing at
instrumented argument and result buffers and a zero status. Calls into
internal engine functions are stepped over (returning 0 in one pass and 1 in
another) because only the wrapper's own marshaling is under test. The tail
jump to the lock release, or a `ret`, ends a pass. Nothing touches the real
title; the script only reads the executable.

Pointer outputs (`Out(slot, cells)` in a layout) get the addresses of a
16-byte-aligned scratch area laid out as the backend lays out its own. Any
call or tail jump that receives a scratch address in rcx, rdx, r8, r9 or a
stack argument slot is followed instead of stepped over (up to a bound), so
the engine code that stores the outputs runs. Every byte written to the
scratch must fall in a slot range the spec declares, and every declared
output must be written in some pass. An output whose store sits behind engine
lookups the stubbed calls cannot satisfy may instead be listed in
`tools/reviewed-pointer-stores.json`; it then passes only when each recorded
store disassembles to the recorded text at its RVA and lands inside the
declared cells.

Arguments passed by reference (`Ref(slot)`) get distinctive non-zero bytes in
their scratch slot and its address in the argument cell. The wrapper, or code
it hands the address to, must read the slot; it may write it back.

Usage: python -I emulate_scarlett_wrappers.py <exe> <scarlett.rs> <catalog.rs> [receipt.json]
"""

import hashlib
import json
import re
import struct
import sys

import pefile
from capstone import CS_ARCH_X86, CS_MODE_64, Cs
from unicorn import (UC_ARCH_X86, UC_HOOK_CODE, UC_HOOK_MEM_READ, UC_HOOK_MEM_UNMAPPED,
                     UC_HOOK_MEM_WRITE, UC_MODE_64, UC_PROT_ALL, Uc, UcError)
from unicorn import x86_const
from unicorn.x86_const import (UC_X86_REG_R8, UC_X86_REG_R9, UC_X86_REG_RAX, UC_X86_REG_RCX,
                               UC_X86_REG_RDX, UC_X86_REG_RIP, UC_X86_REG_RSP)

EXPECTED_SHA256 = "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993"
ARGS, RESULTS, CTX, STACK = 0x1000_0000, 0x1000_1000, 0x1000_2000, 0x2000_0000
SCRATCH = 0x1000_4000  # 16-byte aligned, inside the mapped argument region
MAX_FOLLOWED = 8  # functions followed per pass because they receive a scratch address
STACK_SIZE = 0x10_0000
SENTINEL = 0x3000_0000
WIDE = {"Entity", "PersistentCharacter", "Vector", "WorldPosition"}
REVIEWED_PATH = __import__("os").path.join(__import__("os").path.dirname(__file__), "reviewed-pointer-stores.json")
REVIEWED = json.load(open(REVIEWED_PATH, encoding="utf-8"))["natives"] if __import__("os").path.exists(REVIEWED_PATH) else {}

exe, scarlett_rs, catalog_rs = sys.argv[1:4]
receipt_path = sys.argv[4] if len(sys.argv) > 4 else None
data = open(exe, "rb").read()
sha = hashlib.sha256(data).hexdigest()
if sha != EXPECTED_SHA256:
    sys.exit(f"refusing: executable SHA-256 {sha}")
pe = pefile.PE(data=data)
base = pe.OPTIONAL_HEADER.ImageBase
image = pe.get_memory_mapped_image()
functions = sorted((f.struct.BeginAddress, f.struct.EndAddress)
                   for f in pe.DIRECTORY_ENTRY_EXCEPTION)

catalog = {m[0]: [k.strip() for k in m[1].split(",") if k.strip()]
           for m in re.findall(r"^\s+(\w+): \"\w+\", \"\w+\", \[([^\]]*)\] ->", open(catalog_rs).read(), re.M)}
results_kind = {m[0]: m[1] for m in re.findall(r"^\s+(\w+): \"\w+\", \"\w+\", \[[^\]]*\] -> (\w+)", open(catalog_rs).read(), re.M)}
scratch_cells = int(re.search(r"pub const SCRATCH_CELLS: usize = (\d+);", open(scarlett_rs).read()).group(1))
specs = []
for m in re.finditer(r"spec!\((\w+), (0x[0-9A-F]+), (0x[0-9A-F]+), (\d+) -> (\d+),\s*\[(.*?)\]\)",
                     open(scarlett_rs).read(), re.S):
    name, h, rva, arg_cells, ret_cells, body = m.groups()
    layout = re.findall(r"(0x[0-9A-F]+): (Arg|Packed|Int\(-?\d+\)|F32\(-?[\d.]+\)|I32\(-?\d+\)|Out\(\d+, \d+\)|Ref\(\d+\))", body)
    specs.append((name, int(h, 16), int(rva, 16), int(arg_cells), int(ret_cells), layout))


def extent(rva):
    for begin, end in functions:
        if begin <= rva < end:
            return begin, end
    return rva, rva + 0x100


def fields(name, layout):
    """Byte ranges our encoder writes: (start, end, description)."""
    kinds = iter(catalog[name])
    out = []
    for offset, put in layout:
        at = int(offset, 16)
        if put == "Arg":
            kind = next(kinds)
            size = 16 if kind in WIDE else (4 if kind == "Float" else 8)
            out.append((at, at + size, f"arg {kind}"))
        elif put == "Packed":
            out.append((at, at + 4, f"packed {next(kinds)}"))
        elif put.startswith("Ref"):
            out.append((at, at + 8, f"ref {next(kinds)}"))
        elif put.startswith(("Int", "Out")):
            out.append((at, at + 8, put))
        else:
            out.append((at, at + 4, put))
    return out


VOLATILE = {"rax", "rcx", "rdx", "r8", "r9", "r10", "r11"}
FULL = {}
for _r in ("ax", "cx", "dx", "bx", "sp", "bp", "si", "di"):
    for _n in (f"r{_r}", f"e{_r}", _r, _r[0] + "l" if _r[1] == "x" else _r + "l"):
        FULL[_n] = f"r{_r}"
for _i in range(8, 16):
    for _n in (f"r{_i}", f"r{_i}d", f"r{_i}w", f"r{_i}b"):
        FULL[_n] = f"r{_i}"
_live_cache = {}


def live_inputs(address):
    """Which argument registers (rcx, rdx, r8, r9) the code at `address`
    reads before writing, and which entry stack offsets ([rsp+N]) it reads,
    from a straight-line scan. A call clobbers the volatile registers. At a
    branch, undecided registers count as live and unread stack slots as not
    read. Used to tell real pointer arguments from leftovers."""
    if address in _live_cache:
        return _live_cache[address]
    scan = Cs(CS_ARCH_X86, CS_MODE_64)
    scan.detail = True
    pending = {"rcx", "rdx", "r8", "r9"}
    live, stack, delta = set(), set(), 0
    code = image[address - base:address - base + 0x400] if base <= address < base + len(image) else b""
    insn, count = None, 0
    for count, insn in enumerate(scan.disasm(code, address)):
        if count >= 96 or not pending and insn.mnemonic in ("ret", "jmp"):
            break
        read, written = insn.regs_access()
        for op in insn.operands:
            if op.type == 3 and op.mem.base and insn.reg_name(op.mem.base) == "rsp":
                stack.add(op.mem.disp - delta)
        for r in read:
            name = FULL.get(insn.reg_name(r))
            if name in pending:
                live.add(name)
                pending.discard(name)
        if insn.mnemonic == "call":
            pending -= VOLATILE
            continue
        if insn.mnemonic == "ret" or insn.mnemonic == "jmp" or insn.mnemonic.startswith("j"):
            break
        for r in written:
            pending.discard(FULL.get(insn.reg_name(r)))
        if insn.mnemonic == "push":
            delta += 8
        elif insn.mnemonic == "pop":
            delta -= 8
        elif insn.mnemonic in ("sub", "add") and insn.op_str.startswith("rsp, ") and insn.operands[1].type == 2:
            delta += insn.operands[1].imm if insn.mnemonic == "sub" else -insn.operands[1].imm
    if insn is None or insn.mnemonic == "jmp" or insn.mnemonic.startswith("j") or count >= 96:
        live |= pending  # undecided at a branch: assume the callee may read it
    _live_cache[address] = (live, stack)
    return live, stack


def outputs(layout):
    """Declared pointer outputs: (argument offset, slot, cells)."""
    out = []
    for offset, put in layout:
        m = re.fullmatch(r"Out\((\d+), (\d+)\)", put)
        if m:
            out.append((int(offset, 16), int(m.group(1)), int(m.group(2))))
    return out


def references(name, layout):
    """Arguments passed by reference: (argument offset, slot, cells)."""
    kinds = iter(catalog[name])
    out = []
    for offset, put in layout:
        if put in ("Arg", "Packed"):
            next(kinds)
        m = re.fullmatch(r"Ref\((\d+)\)", put)
        if m:
            out.append((int(offset, 16), int(m.group(1)), 2 if next(kinds) in WIDE else 1))
    return out


def emulate(rva, internal_return, outs=(), refs=()):
    uc = Uc(UC_ARCH_X86, UC_MODE_64)
    size = (len(image) + 0xFFF) & ~0xFFF
    uc.mem_map(base, size, UC_PROT_ALL)
    uc.mem_write(base, image)
    for region, length in ((ARGS & ~0xFFFF, 0x10000), (STACK, STACK_SIZE), (SENTINEL, 0x1000)):
        uc.mem_map(region, length, UC_PROT_ALL)
    uc.mem_write(CTX, ARGS.to_bytes(8, "little") + RESULTS.to_bytes(8, "little") + b"\0" * 16)
    uc.mem_write(ARGS, bytes(range(1, 129)) * 2)  # distinctive, non-zero argument bytes
    for offset, slot, cells in refs:
        uc.mem_write(SCRATCH + slot * 8, bytes(range(0x41, 0x41 + cells * 8)))
    outs = list(outs) + list(refs)  # both hand the wrapper scratch addresses
    for offset, slot, _ in outs:
        uc.mem_write(ARGS + offset, (SCRATCH + slot * 8).to_bytes(8, "little"))
    scratch_end = SCRATCH + scratch_cells * 8
    # As after a call: rsp is 8 modulo 16 at the entry, so aligned stack moves work.
    rsp = STACK + STACK_SIZE - 0x1008
    uc.mem_write(rsp, SENTINEL.to_bytes(8, "little"))
    uc.reg_write(UC_X86_REG_RSP, rsp)
    uc.reg_write(UC_X86_REG_RCX, CTX)
    begin, end = extent(rva)
    start, stop = base + begin, base + end
    scan = Cs(CS_ARCH_X86, CS_MODE_64)
    scan.detail = True
    ymm_sites = {}

    def patch_ymm(lo, hi):
        for insn in scan.disasm(bytes(uc.mem_read(lo, hi - lo)), lo):
            if insn.mnemonic == "vzeroupper" or ("ymm" in insn.op_str and insn.mnemonic.startswith("vmov")):
                ymm_sites[insn.address] = insn
                uc.mem_write(insn.address, b"\x90" * insn.size)

    patch_ymm(start, stop)
    reads, writes, escapes = [], [], []
    # Followed functions (absolute ranges) and what the scratch saw.
    followed, scratch_writes, scratch_reads, unfollowed = [], [], [], []
    unsupported = set()  # three-operand VEX forms the model would run wrongly
    aligned = []  # (scratch offset, 16-byte aligned) for each aligned vector access
    state = {"after_call": None, "steps": 0, "mapped": 0, "last_followed": False}

    def in_followed(address):
        return any(lo <= address < hi for lo, hi in followed)

    def scratch_args(uc, address):
        """Argument registers and stack argument slots that hold a scratch
        address and that the code at `address` consumes (`live_inputs`)."""
        live_regs, stack_reads = live_inputs(address)
        found = []
        for reg, label in ((UC_X86_REG_RCX, "rcx"), (UC_X86_REG_RDX, "rdx"),
                           (UC_X86_REG_R8, "r8"), (UC_X86_REG_R9, "r9")):
            if label in live_regs and SCRATCH <= uc.reg_read(reg) < scratch_end:
                found.append(label)
        sp = uc.reg_read(UC_X86_REG_RSP)
        # [rsp] is the return address; arguments 5.. start at [rsp+0x28].
        for i in range(8):
            offset = 0x28 + 8 * i
            value = int.from_bytes(uc.mem_read(sp + offset, 8), "little")
            if offset in stack_reads and SCRATCH <= value < scratch_end:
                found.append(f"[rsp+{offset:#x}]")
        return found
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    md.detail = True
    # The CPU model lacks 256-bit AVX; ymm moves are carried out here so
    # their exact memory ranges are still recorded.
    shadow = {}

    def ymm_move(uc, insn):
        if insn.mnemonic == "vzeroupper":
            return True
        if insn.mnemonic not in ("vmovups", "vmovaps", "vmovdqu", "vmovdqa") or "ymm" not in insn.op_str:
            return False
        reg_op, mem_op = (insn.operands[0], insn.operands[1])
        store = reg_op.type == 3  # X86_OP_MEM first: a store
        if store:
            reg_op, mem_op = mem_op, reg_op
        base_name = insn.reg_name(mem_op.mem.base).upper()
        address = uc.reg_read(getattr(x86_const, f"UC_X86_REG_{base_name}")) + mem_op.mem.disp
        name = insn.reg_name(reg_op.reg)
        if store:
            uc.mem_write(address, shadow.get(name, b"\0" * 32))
            if RESULTS <= address < RESULTS + 0x100:
                writes.append((address - RESULTS, 32))
            if address < scratch_end and address + 32 > SCRATCH:
                scratch_writes.append((address - SCRATCH, 32))
        else:
            shadow[name] = bytes(uc.mem_read(address, 32))
            if ARGS <= address < ARGS + 0x100:
                reads.append((address - ARGS, 32))
        return True

    def operand_address(uc, insn, op):
        if op.mem.base == 0:
            address = 0
        elif insn.reg_name(op.mem.base) == "rip":
            address = insn.address + insn.size
        else:
            address = uc.reg_read(getattr(x86_const, f"UC_X86_REG_{insn.reg_name(op.mem.base).upper()}"))
        if op.mem.index:
            index = uc.reg_read(getattr(x86_const, f"UC_X86_REG_{insn.reg_name(op.mem.index).upper()}"))
            address += index * op.mem.scale
        return (address + op.mem.disp) & (2**64 - 1)

    def xmm(name):
        return getattr(x86_const, f"UC_X86_REG_{name.upper()}")

    def lanes(value):
        return [struct.unpack("<f", ((value >> (32 * i)) & 0xFFFFFFFF).to_bytes(4, "little"))[0]
                for i in range(4)]

    MASK128 = (1 << 128) - 1

    def source(uc, insn, op, size):
        """A register or memory source operand, as an integer of `size` bytes."""
        if op.type == 1:
            return uc.reg_read(xmm(insn.reg_name(op.reg))) & ((1 << (8 * size)) - 1)
        return int.from_bytes(uc.mem_read(operand_address(uc, insn, op), size), "little")

    def from_lanes(values):
        return sum(int.from_bytes(struct.pack("<f", v), "little") << (32 * i) for i, v in enumerate(values))

    def vex_fallback(uc, insn):
        """Carry out the 128-bit AVX instructions this CPU model lacks or
        mis-executes. The model runs a three-operand VEX form as the
        two-operand SSE form, dropping the first source, so those are
        computed here. Returns True when the instruction was handled."""
        m = insn.mnemonic
        ops = insn.operands
        three = len(ops) >= 3 and ops[0].type == 1 and ops[1].type == 1
        if three and m in ("vandps", "vandpd", "vandnps", "vorps", "vorpd", "vxorps", "vxorpd", "vpand", "vpor", "vpxor"):
            a = source(uc, insn, ops[1], 16)
            b = source(uc, insn, ops[2], 16)
            value = {"and": a & b, "or": a | b, "xor": a ^ b, "andn": ~a & b & MASK128}[
                m.lstrip("v").lstrip("p").removesuffix("ps").removesuffix("pd") or "and"]
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), value)
            return True
        if three and m in ("vaddss", "vsubss", "vmulss", "vdivss", "vminss", "vmaxss", "vmovss"):
            a = lanes(source(uc, insn, ops[1], 16))
            b = lanes(source(uc, insn, ops[2], 4))[0]
            x = a[0]
            a[0] = {"vaddss": lambda: x + b, "vsubss": lambda: x - b, "vmulss": lambda: x * b,
                    "vdivss": lambda: x / b if b else float("inf"), "vminss": lambda: min(x, b),
                    "vmaxss": lambda: max(x, b), "vmovss": lambda: b}[m]()
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), from_lanes(a))
            return True
        if three and m == "vshufpd" and ops[3].type == 2:
            a, b, imm = source(uc, insn, ops[1], 16), source(uc, insn, ops[2], 16), ops[3].imm
            low = (a >> (64 * (imm & 1))) & (2**64 - 1)
            high = (b >> (64 * ((imm >> 1) & 1))) & (2**64 - 1)
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), low | (high << 64))
            return True
        if three and m == "vshufps" and ops[3].type == 2:
            a, b, imm = source(uc, insn, ops[1], 16), source(uc, insn, ops[2], 16), ops[3].imm
            pick = lambda v, i: (v >> (32 * ((imm >> (2 * i)) & 3))) & 0xFFFFFFFF  # noqa: E731
            value = pick(a, 0) | pick(a, 1) << 32 | pick(b, 2) << 64 | pick(b, 3) << 96
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), value)
            return True
        if three and m == "vinsertps" and ops[3].type == 2:
            a, imm = source(uc, insn, ops[1], 16), ops[3].imm
            if ops[2].type == 1:
                element = (source(uc, insn, ops[2], 16) >> (32 * ((imm >> 6) & 3))) & 0xFFFFFFFF
            else:
                element = source(uc, insn, ops[2], 4)
            lane = (imm >> 4) & 3
            value = (a & ~(0xFFFFFFFF << (32 * lane)) & MASK128) | (element << (32 * lane))
            for i in range(4):
                if imm & (1 << i):
                    value &= ~(0xFFFFFFFF << (32 * i)) & MASK128
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), value)
            return True
        if m == "vbroadcastss" and ops[0].type == 1 and ops[1].type == 3:
            word = int.from_bytes(uc.mem_read(operand_address(uc, insn, ops[1]), 4), "little")
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), sum(word << (32 * i) for i in range(4)))
            return True
        cmp = re.fullmatch(r"vcmp(\w+?)ps", m)
        if cmp and len(ops) == 3 and ops[0].type == 1 and ops[1].type == 1:
            a = lanes(uc.reg_read(xmm(insn.reg_name(ops[1].reg))))
            if ops[2].type == 1:
                b = lanes(uc.reg_read(xmm(insn.reg_name(ops[2].reg))))
            else:
                b = lanes(int.from_bytes(uc.mem_read(operand_address(uc, insn, ops[2]), 16), "little"))
            predicate = cmp.group(1).split("_")[0]
            tests = {"eq": lambda x, y: x == y, "lt": lambda x, y: x < y, "le": lambda x, y: x <= y,
                     "neq": lambda x, y: not x == y, "nlt": lambda x, y: not x < y,
                     "nle": lambda x, y: not x <= y, "unord": lambda x, y: x != x or y != y,
                     "ord": lambda x, y: x == x and y == y}
            if predicate not in tests:
                return False
            mask = sum(0xFFFFFFFF << (32 * i) for i in range(4) if tests[predicate](a[i], b[i]))
            uc.reg_write(xmm(insn.reg_name(ops[0].reg)), mask)
            return True
        return False

    def on_code(uc, address, size, _):
        state["steps"] += 1
        if state["steps"] > (50000 if outs else 5000):
            uc.emu_stop()
            return
        if not (start <= address < stop or in_followed(address)) and outs:
            # A call or tail jump left the code under test. Follow it when it
            # receives a scratch address: that code may store an output.
            receives = scratch_args(uc, address)
            if receives and base <= address < base + len(image):
                if len(followed) < MAX_FOLLOWED:
                    lo, hi = extent(address - base)
                    followed.append((base + lo, base + hi))
                    patch_ymm(base + lo, base + hi)
                    state["after_call"] = None
                    # Restart here so the patched code is fetched afresh.
                    uc.reg_write(UC_X86_REG_RIP, address)
                    return
                else:
                    unfollowed.append(f"{address - base:#x} gets {receives}")
            if not in_followed(address) and state["after_call"] is None and state["last_followed"]:
                # Tail jump out of a followed function: return to its caller.
                sp = uc.reg_read(UC_X86_REG_RSP)
                state["after_call"] = int.from_bytes(uc.mem_read(sp, 8), "little")
        if start <= address < stop or in_followed(address):
            state["last_followed"] = not (start <= address < stop)
            if address in ymm_sites:
                ymm_move(uc, ymm_sites[address])
                return  # the NOP in its place executes next
            # Unicorn reports a wrong size for instructions it cannot decode.
            insn = next(md.disasm(bytes(uc.mem_read(address, 16)), address), None)
            if insn and insn.mnemonic.startswith("v"):
                if vex_fallback(uc, insn):
                    uc.reg_write(UC_X86_REG_RIP, address + insn.size)
                    return
                ops = insn.operands
                if insn.mnemonic in ("vmovaps", "vmovapd", "vmovdqa"):
                    for op in ops:
                        if op.type == 3:
                            target = operand_address(uc, insn, op)
                            if SCRATCH <= target < scratch_end:
                                aligned.append((target - SCRATCH, target % 16 == 0))
                if (len(ops) >= 3 and ops[0].type == 1 and ops[1].type == 1
                        and ops[0].reg != ops[1].reg and insn.mnemonic != "vzeroupper"):
                    unsupported.add(f"{insn.mnemonic} {insn.op_str} at +{address - base:#x}")
            size = insn.size if insn else size
            state["after_call"] = address + size if insn and insn.mnemonic == "call" else None
            if insn and insn.mnemonic == "call" and not state["last_followed"]:
                for reg, label in ((UC_X86_REG_RCX, "rcx"), (UC_X86_REG_RDX, "rdx"),
                                   (UC_X86_REG_R8, "r8"), (UC_X86_REG_R9, "r9")):
                    value = uc.reg_read(reg)
                    if ARGS <= value < ARGS + 0x80:
                        escapes.append(f"{label}=args+{value - ARGS:#x} at +{address - base:#x}")
            return
        ret = state["after_call"]
        if ret is not None:
            # Step over an internal call: pop its return address, fake a result.
            sp = uc.reg_read(UC_X86_REG_RSP)
            uc.reg_write(UC_X86_REG_RSP, sp + 8)
            uc.reg_write(UC_X86_REG_RAX, internal_return)
            uc.reg_write(UC_X86_REG_RIP, ret)
            state["after_call"] = None
            return
        uc.emu_stop()  # tail jump or ret out of the wrapper

    def on_read(uc, access, address, size, value, _):
        if ARGS <= address < ARGS + 0x100:
            reads.append((address - ARGS, size))
        if address < scratch_end and address + size > SCRATCH:
            scratch_reads.append((address - SCRATCH, size))

    def on_write(uc, access, address, size, value, _):
        if address < scratch_end and address + size > SCRATCH:
            scratch_writes.append((address - SCRATCH, size))
        if RESULTS <= address < RESULTS + 0x100:
            writes.append((address - RESULTS, size))
        elif ARGS <= address < ARGS + 0x100:
            writes.append(("args", address - ARGS, size))

    def on_unmapped(uc, access, address, size, value, _):
        if state["mapped"] > (256 if outs else 64):
            return False
        state["mapped"] += 1
        uc.mem_map(address & ~0xFFF, 0x1000, UC_PROT_ALL)
        return True

    uc.hook_add(UC_HOOK_CODE, on_code)
    uc.hook_add(UC_HOOK_MEM_READ, on_read)
    uc.hook_add(UC_HOOK_MEM_WRITE, on_write)
    uc.hook_add(UC_HOOK_MEM_UNMAPPED, on_unmapped)
    error = None
    try:
        uc.emu_start(start, SENTINEL, count=200000 if outs else 20000)
    except UcError as e:
        error = f"{e} at {uc.reg_read(UC_X86_REG_RIP) - base:#x}"
    pointer = {"followed": [f"{lo - base:#x}" for lo, _ in followed], "writes": scratch_writes,
               "reads": scratch_reads, "unfollowed": unfollowed, "unsupported": sorted(unsupported),
               "aligned": aligned}
    return reads, writes, escapes, error, pointer


def reviewed_store_problem(review, slot, cells):
    """Why a reviewed store does not cover output `slot`, or None when it does."""
    if review.get("slot") != slot:
        return "reviewed for another slot"
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    covered = set()
    for store in review["stores"]:
        rva = int(store["rva"], 16)
        insn = next(md.disasm(image[rva:rva + 16], base + rva), None)
        text = f"{insn.mnemonic} {insn.op_str}" if insn else None
        if text != store["insn"]:
            return f"reviewed store at {store['rva']} is now {text!r}"
        if store["offset"] + store["size"] > cells * 8:
            return f"reviewed store at {store['rva']} passes the declared cells"
        covered |= set(range(store["offset"], store["offset"] + store["size"]))
    if not covered:
        return "reviewed entry lists no store"
    return None


def main():
    report, failures = [], 0
    for name, h, rva, arg_cells, ret_cells, layout in specs:
        reads, writes, escapes, errors = set(), set(), set(), []
        outs = outputs(layout)
        refs = references(name, layout)
        scratch_writes, scratch_reads, followed, unfollowed, per_pass = set(), set(), [], set(), {}
        unsupported, aligned = set(), set()
        for value in (0, 1):
            r, w, e, err, pointer = emulate(rva, value, outs, refs)
            reads |= set(r)
            writes |= {x for x in w if not (isinstance(x, tuple) and x[0] == "args")}
            escapes |= set(e)
            scratch_writes |= set(pointer["writes"])
            scratch_reads |= set(pointer["reads"])
            followed += [f for f in pointer["followed"] if f not in followed]
            unfollowed |= set(pointer["unfollowed"])
            unsupported |= set(pointer["unsupported"])
            aligned |= set(pointer["aligned"])
            per_pass[f"internal_return_{value}"] = sorted(f"+{o:#x}/{s}" for o, s in pointer["writes"])
            if err:
                errors.append(err)
        read_bytes = {o + i for o, s in reads for i in range(s)}
        encoded = fields(name, layout)
        problems, notes = [], []
        for o, s in reads:
            if o + s > arg_cells * 8:
                problems.append(f"reads args+{o:#x}..+{o + s:#x} beyond {arg_cells} cells")
        for lo, hi, what in encoded:
            if not any(b in read_bytes for b in range(lo, hi)):
                if escapes:
                    continue  # read inside an internal function we stepped over
                if what.startswith(("arg", "packed", "ref")):
                    problems.append(f"encoded {what} at +{lo:#x} is never read")
                else:
                    notes.append(f"constant {what} at +{lo:#x} is ignored by the wrapper")
        write_bytes = {o + i for o, s in writes for i in range(s)}
        if ret_cells and not any(b in write_bytes for b in range(0, 4)):
            problems.append("no result write at +0")
        if any(b >= max(ret_cells, 1) * 8 for b in write_bytes):
            problems.append(f"writes results beyond {ret_cells} cells: {sorted(writes)}")
        if errors:
            problems.append(f"emulation stopped: {errors[0]}")
        if ret_cells == 0 and write_bytes:
            problems.append(f"unit native writes results {sorted(writes)}")
        declared = {slot * 8 + i for _, slot, cells in outs for i in range(cells * 8)}
        referenced = {slot * 8 + i for _, slot, cells in refs for i in range(cells * 8)}
        scratch_bytes = {o + i for o, s in scratch_writes for i in range(s)}
        scratch_read_bytes = {o + i for o, s in scratch_reads for i in range(s)}
        for offset, slot, cells in refs:
            if not any(b in scratch_read_bytes for b in range(slot * 8, (slot + cells) * 8)):
                problems.append(f"argument by reference at args+{offset:#x} (slot {slot}) is never read")
        declared_writes = declared | referenced
        stray = sorted(scratch_bytes - declared_writes)
        if stray:
            problems.append(f"writes scratch bytes {stray[0]:#x}..{stray[-1]:#x} outside the declared outputs")
        for offset, slot, cells in outs:
            if not any(b in scratch_bytes for b in range(slot * 8, (slot + cells) * 8)):
                review = REVIEWED.get(name)
                failed = reviewed_store_problem(review, slot, cells) if review else "no reviewed store"
                if failed:
                    problems.append(f"output at args+{offset:#x} (slot {slot}) is never written ({failed})")
                else:
                    notes.append(f"output slot {slot} written by reviewed store(s) "
                                 + ", ".join(st["rva"] for st in review["stores"]))
        for offset, ok in sorted(aligned):
            if not ok:
                problems.append(f"aligned vector access at scratch+{offset:#x} is not 16-byte aligned")
        unwritten = sorted(declared - scratch_bytes)
        if unwritten:
            notes.append(f"declared scratch bytes never written: {unwritten[0]:#x}..{unwritten[-1]:#x}")
        if unsupported:
            problems.append(f"unemulated three-operand AVX: {sorted(unsupported)}")
        if unfollowed:
            problems.append(f"scratch address reaches code past the follow bound: {sorted(unfollowed)}")
        status = "ok" if not problems else "FAIL"
        failures += bool(problems)
        entry = {
            "native": name, "rva": f"{rva:#010x}", "status": status,
            "arg_reads": sorted(f"+{o:#x}/{s}" for o, s in reads),
            "result_writes": sorted(f"+{o:#x}/{s}" for o, s in writes),
            "encoded": [f"+{lo:#x}..+{hi:#x} {what}" for lo, hi, what in encoded],
            "escaped_args_pointer": sorted(escapes), "problems": problems, "notes": notes,
            "emulator_errors": errors,
        }
        if outs or refs:
            entry["pointer_outputs"] = {
                "declared": [f"args+{o:#x} -> scratch slot {slot} ({cells} cells)" for o, slot, cells in outs],
                "by_reference": [f"args+{o:#x} -> scratch slot {slot} ({cells} cells)" for o, slot, cells in refs],
                "followed_functions": followed,
                "scratch_writes": sorted(f"+{o:#x}/{s}" for o, s in scratch_writes),
                "scratch_writes_by_pass": per_pass,
                "scratch_reads": sorted(f"+{o:#x}/{s}" for o, s in scratch_reads),
                "aligned_vector_accesses": sorted(f"+{o:#x}" for o, _ in aligned),
            }
        report.append(entry)
        print(f"{status:4} {name:32} reads {entry['arg_reads']} writes {entry['result_writes']}"
              + (f" escapes {sorted(escapes)}" if escapes else "")
              + (f" scratch w{entry['pointer_outputs']['scratch_writes']} r{entry['pointer_outputs']['scratch_reads']}"
                 f" via {followed}" if outs or refs else "")
              + (f" PROBLEMS {problems}" if problems else "")
              + (f" notes {notes}" if notes else ""))

    print(f"{len(specs)} wrappers emulated, {failures} with problems, sha256 {sha}")
    if receipt_path:
        json.dump({"executable_sha256": sha, "method": __doc__.strip().splitlines()[0],
                   "wrappers": report, "failures": failures}, open(receipt_path, "w"), indent=1)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
