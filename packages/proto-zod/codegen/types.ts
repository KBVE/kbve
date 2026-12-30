/**
 * Configuration types for the proto → Zod generator.
 *
 * The ProtoZodConfig drives all codegen behavior: which messages to include,
 * how fields map to Zod expressions, enum handling, type guards, and more.
 */

/** Per-enum configuration */
export interface EnumConfig {
	/** How to represent this enum in Zod output */
	mode: 'string' | 'enum' | 'const_array';
	/** Strip this prefix from values before casing. Auto-detected if omitted. */
	stripPrefix?: string;
	/** Case transform for values. Default: 'lowercase'. */
	caseTransform?: 'lowercase' | 'kebab-case' | 'none';
	/** Manual overrides: enum value name → output string */
	valueOverrides?: Record<string, string>;
	/** Skip the zero/UNSPECIFIED value? Default: true. */
	skipUnspecified?: boolean;
}

/** Const array export derived from a proto enum */
export interface ConstArrayConfig {
	/** Export name, e.g., "OSRSEquipmentSlots" */
	name: string;
	/** Fully qualified source enum, e.g., "kbve.osrs.OSRSSlot" */
	sourceEnum: string;
	/** Type alias name, e.g., "OSRSEquipmentSlot" */
	typeName?: string;
	/** Also emit a z.enum() schema? If so, its name. */
	zodSchemaName?: string;
}

/**
 * Numeric const-object export derived from a proto enum, preserving the integer
 * values (bitmask flags, status codes) the wire/DB layers actually use — unlike
 * ConstArrayConfig, which emits the value names as strings.
 */
export interface NumericEnumConfig {
	/** Export name, e.g., "Capability" */
	name: string;
	/** Fully qualified source enum, e.g., "jobboard.Capability" */
	sourceEnum: string;
	/** Value-union type alias name, e.g., "CapabilityValue". */
	typeName?: string;
	/** Also emit a z.union([z.literal(...)]) schema? If so, its name. */
	zodSchemaName?: string;
}

/** Extra field to inject into a message (MDX-only, not in proto) */
export interface ExtraField {
	name: string;
	/** Raw Zod expression, e.g., "z.string().optional()" */
	zodExpr: string;
	/** Optional inline comment */
	comment?: string;
}

/** Type guard function definition */
export interface TypeGuardConfig {
	name: string;
	/** The type this guard receives as parameter */
	inputType: string;
	/** Return type annotation */
	returnType: string;
	/** Whether this is a type predicate (uses `is`) */
	isTypePredicate: boolean;
	/** Function body (raw code string) */
	body: string;
}

/** Helper function to append verbatim */
export interface HelperConfig {
	name: string;
	/** Full function code including export/signature/body */
	code: string;
}

/** Post-amble schema (depends on generated schemas, emitted after them) */
export interface PostambleConfig {
	/** Schema name identifier (for dependency ordering) */
	name: string;
	/** Raw TypeScript code */
	code: string;
}

/** Root configuration for proto → Zod generation */
export interface ProtoZodConfig {
	/**
	 * Fully qualified message names to include. Omitted = include all
	 * non-excluded; an explicit empty array = include no messages (e.g.
	 * enums-only configs that emit numericEnums/constArrays exclusively).
	 */
	include?: string[];
	/** Fully qualified message names to exclude. */
	exclude?: string[];

	/** How to emit oneof groups. Default: 'flattened_union'. */
	oneofMode?: 'flattened_union' | 'discriminated_objects';

	/** Field renames: "pkg.Message.field" → "new_name" */
	renames?: Record<string, string>;

	/** Override generated schema const name: "pkg.Message" → "CustomSchemaName" */
	schemaNames?: Record<string, string>;
	/** Override generated type name: "pkg.Message" → "CustomTypeName" */
	typeNames?: Record<string, string>;

	/** Messages that get .passthrough() */
	passthrough?: string[];

	/** Fields that get .nullable().optional(). Supports wildcards: "pkg.Msg.*" */
	nullable?: string[];

	/** Fields a server always sends, so never .optional(); a nullable one is only .nullable(). Wildcards: "pkg.Msg.*" */
	required?: string[];

	/**
	 * Fields a row may leave out, read as the proto3 default as canonical proto3
	 * JSON reads them. Supports wildcards: "pkg.Msg.*"
	 */
	omittable?: string[];

	/** Messages that refuse keys they do not have (.strict()). */
	strict?: string[];

	/** Per-message refinement appended after the object: "pkg.Msg" → ".refine(...)" */
	messageRefinements?: Record<string, string>;

	/** Integer fields check their proto range, as a proto3 JSON reader does. */
	integerRanges?: boolean;

	/** Per-field Zod refinement appended after base type: "pkg.Msg.field" → ".min(1).max(99)" */
	refinements?: Record<string, string>;

	/** Per-field transform: "pkg.Msg.field" → "(s) => s.toLowerCase()" */
	transforms?: Record<string, string>;

	/** Per-enum configuration */
	enums?: Record<string, EnumConfig>;

	/** Const array exports from enums (value names as strings) */
	constArrays?: ConstArrayConfig[];

	/** Numeric const-object exports from enums (preserve integer values) */
	numericEnums?: NumericEnumConfig[];

	/** Extra MDX-only fields to inject per message */
	extraFields?: Record<string, ExtraField[]>;

	/** Completely override a field's Zod expression */
	fieldOverrides?: Record<string, string>;

	/** Type guard function definitions */
	typeGuards?: TypeGuardConfig[];

	/** Helper functions appended verbatim */
	helpers?: HelperConfig[];

	/** Preamble: raw TypeScript code blocks emitted before generated schemas */
	preamble?: string[];

	/** Postamble: schemas that depend on generated schemas, emitted after them */
	postamble?: PostambleConfig[];
}

/** Options for the main generator function */
export interface GenerateZodOptions {
	/** Path to the FileDescriptorSet binary (.binpb) */
	descriptorPath: string;
	/** Path to the zod-config.json */
	configPath: string;
	/** Output file path for the generated .ts */
	outputPath: string;
	/** Zod import source. Default: 'zod' */
	zodImport?: string;
	/** Filter to proto package(s), e.g., 'kbve.osrs' or ['kbve.osrs', 'kbve.common'] */
	protoPackage?: string | string[];
}
