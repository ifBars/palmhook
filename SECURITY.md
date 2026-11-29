# Security

Palmhook runs inside the game process, and mods are ordinary native code with your user rights. Report problems that could let a mod, a crafted file or a download harm a user's computer privately, not in a public issue.

## Report a vulnerability

Use GitHub's private reporting: open the repository's **Security** tab and choose **Report a vulnerability**. Include what is affected (crate, file, version or commit), how to reproduce it, and what an attacker could do. Do not include game files.

You will get an answer through the advisory. Fixes are released as soon as they are ready, and the advisory is published with credit unless you ask otherwise.

## Scope

In scope: the SDK, the mod host and overlay crates, the mod menu, the adapter patches, the tools, the website build, and the installer once it exists.

Out of scope: the runtimes themselves (report those to their projects), the game, and the fact that a mod you choose to install can do anything your user account can. Palmhook checks that a mod matches the game build; it does not sandbox mods.
