//! The website's Rust examples must compile against the current SDK.

#[allow(dead_code)]
mod partner {
    include!("../../../website/examples/partner.rs");
}

#[allow(dead_code)]
mod observe {
    include!("../../../website/examples/observe.rs");
}

#[allow(dead_code)]
mod menu {
    include!("../../../website/examples/menu.rs");
}

#[allow(dead_code)]
mod reference {
    include!("../../../website/examples/reference.rs");
}

#[test]
fn website_examples_compile() {}
