pub const MAGIC: &str = "fmt.magic";

pub const VERSION: &str = "fmt.version";

pub const TRUNCATED: &str = "fmt.truncated";

pub const COUNT: &str = "fmt.count";

pub const LIMIT: &str = "fmt.limit";

pub const YBN_UNSUPPORTED: &str = "fmt.ybn.unsupported";

pub const YBN_KEY: &str = "fmt.ybn.key";

pub const YBN_ARGS: &str = "fmt.ybn.args";

pub const YBN_OPCODE: &str = "fmt.ybn.opcode";

pub const YBN_LAYOUT: &str = "fmt.ybn.layout";

pub const YSCF_FIELD: &str = "fmt.yscf.field";

pub const YSV_FIELD: &str = "fmt.ysv.field";

pub const YSTL_FIELD: &str = "fmt.ystl.field";

pub const CODEC_INVALID: &str = "fmt.codec.invalid";

pub const CODEC_NAME: &str = "fmt.codec.name";

pub const YSSD_CODEC: &str = "fmt.yssd.codec";

pub const YCG_CODEC: &str = "fmt.ycg.codec";

pub const YCG_UNSUPPORTED: &str = "fmt.ycg.unsupported";

pub const ALL_CODES: &[&str] = &[
    MAGIC,
    VERSION,
    TRUNCATED,
    COUNT,
    LIMIT,
    YBN_UNSUPPORTED,
    YBN_KEY,
    YBN_ARGS,
    YBN_OPCODE,
    YBN_LAYOUT,
    YSCF_FIELD,
    YSV_FIELD,
    YSTL_FIELD,
    CODEC_INVALID,
    CODEC_NAME,
    YSSD_CODEC,
    YCG_CODEC,
    YCG_UNSUPPORTED,
];

pub fn is_registered(code: &str) -> bool {
    ALL_CODES.contains(&code)
}
