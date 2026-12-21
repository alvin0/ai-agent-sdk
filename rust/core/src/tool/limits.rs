pub const TOOLS: u32 = 1_024;
pub const NAME_BYTES: u32 = 256;
pub const DESCRIPTION_BYTES: u32 = 16 * 1024;
pub const SCHEMA_BYTES: u32 = 256 * 1024;
pub const SCHEMA_DEPTH: u32 = 32;
pub const SCHEMA_NODES: u32 = 16_384;
pub const SCHEMA_FIELDS: u32 = 512;
pub const SCHEMA_ARRAY_ITEMS: u32 = 1_024;
pub const SCHEMA_KEY_BYTES: u32 = 256;

pub const DEFINITION_LIMITS: [(&str, u32); 9] = [
    ("tools", TOOLS),
    ("nameBytes", NAME_BYTES),
    ("descriptionBytes", DESCRIPTION_BYTES),
    ("schemaBytes", SCHEMA_BYTES),
    ("schemaDepth", SCHEMA_DEPTH),
    ("schemaNodes", SCHEMA_NODES),
    ("schemaFields", SCHEMA_FIELDS),
    ("schemaArrayItems", SCHEMA_ARRAY_ITEMS),
    ("schemaKeyBytes", SCHEMA_KEY_BYTES),
];

pub const DUPLICATE_TOOL: &str = "DUPLICATE_TOOL";
pub const INVALID_TOOL: &str = "INVALID_TOOL";
pub const UNKNOWN_TOOL_FILTER: &str = "UNKNOWN_TOOL_FILTER";
