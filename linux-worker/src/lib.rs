pub const PORT: u16 = 17891;
pub const STORE_ORIGIN: &str = "chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb";
pub const PROTOCOL: &str = "chutey-linux-v1";
pub const BASELINE: &str = "4c6a9a89620a7de63a0331bbd7f1f5bf403b5d3a";
pub const BUILD: &str = match option_env!("CHUTE_BUILD_COMMIT") {
    Some(value) => value,
    None => "uncommitted",
};

pub mod reliability;
