pub mod evidence;

#[macro_export]
macro_rules! evidence {
    ($name:literal) => {
        $crate::evidence::rows(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/",
            $name
        )))
    };
}

#[macro_export]
macro_rules! repo_str {
    ($name:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $name))
    };
}

#[macro_export]
macro_rules! repo_bytes {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $name))
    };
}
