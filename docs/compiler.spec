// Self-hosting specification of the spec-lang compiler (`specc`) and LLM hole-filling pipeline.

use std::flow::Approval;
use std::resilience::Bulkhead;

type SpecHash = String;

#[wire(snake_case)]
type WireCase = SnakeCase | KebabCase | CamelCase | PascalCase | ScreamingSnake | Lowercase;

type ReactiveTarget = None | Leptos;

type CodegenOptions {
    serde: bool,
    reactive: ReactiveTarget,
    reactive_cfg: Option<String>,
    external_std: Option<String>,
    external_mods: Map<Name, String>,
    only_types: bool,
    only_systems: Set<Name>,
}

type Ir {
    spec_hash: SpecHash,
    modules: Map<Name, ModuleDef>,
    type_aliases: Map<Name, TypeAliasDef>,
    type_unions: Map<Name, TypeUnionDef>,
    machines: Map<Name, MachineDef>,
    systems: Map<Name, SystemDef>,
    holes: Map<HoleId, HoleSpec>,
}

type EventParamSpec {
    name: Name,
    ty: String,
}

type FieldUpdateSpec {
    field: Name,
    expr: String,
}

type TransitionSpec {
    from: Name,
    to: Name,
    event: Name,
    event_params: Vec<EventParamSpec>,
    field_updates: Vec<FieldUpdateSpec>,
    spread_prev: bool,
    guard: Option<String>,
}

type AtomicSpec {
    name: Name,
    params: Vec<EventParamSpec>,
    requires: Vec<String>,
    steps: Vec<AtomicStepSpec>,
}

type AtomicStepSpec {
    field: Name,
    from: String,
    to: Name,
    event: Name,
    event_args: Vec<String>,
}

type HoleSpec {
    id: HoleId,
    is_effect: bool,
    is_async: bool,
    signature: FnSig,
    allowed_io: Set<EffectSig>,
    invariants: Vec<InvariantId>,
}

enum Target {
    Rust -> Python on SwitchToPython,
    Python -> Rust on SwitchToRust,
}

enum HoleJob {
    Unfilled { spec: HoleSpec }
        -> Synthesizing on Start,

    Synthesizing { spec: HoleSpec, attempt: u8, feedback: Option<Diagnostic> }
        -> Checking on CandidateReady
        -> NeedsHuman on ModelError,

    Checking { spec: HoleSpec, code: Code, attempt: u8 }
        -> Verified on ChecksPassed
        -> Synthesizing on ChecksFailed when attempt < 5
        -> NeedsHuman on ChecksFailed when attempt >= 5,

    Verified { spec: HoleSpec, code: Code }
        -> Unfilled on SpecChanged,

    NeedsHuman { spec: HoleSpec, reason: Error }
        -> Checking on HumanOverride,
}

enum Build {
    Idle
        -> Parsing on Compile,

    Parsing { source: SourceTree }
        -> LoadingModules on ParseOk,

    LoadingModules { ast: Ast }
        -> Checking on ModulesResolved,

    Checking { pkg: LoadedPackage }
        -> Verifying on CheckOk,

    Verifying { ir: Ir }
        -> Scaffolding on VerifyOk,

    Scaffolding { ir: Ir, proofs: ProofReport }
        -> FillingHoles on ScaffoldOk,

    FillingHoles { ir: Ir, scaffold: Scaffold }
        -> FinalTesting on AllHolesVerified
        -> BlockedOnHuman on HoleNeedsHuman,

    FinalTesting { ir: Ir, scaffold: Scaffold }
        -> Built on SuitePassed,

    BlockedOnHuman { ir: Ir }
        -> FillingHoles on HumanResolved,

    Built { artifact: ReleaseBundle, ir: Ir }
        -> Idle on Reset,

    Failed { reason: String }
        -> Idle on Reset,

    // Any active stage can fail cleanly into Failed
    * -> Failed on StageError,
}

system SpecCompiler {
    target: Target = Rust,
    max_parallel_holes: usize,
    build: Build = Idle,
    synth_bulkhead: Bulkhead,
    human_override: Approval<HoleId>,
    holes: Map<HoleId, HoleJob>,
}

invariant SpecCompiler {
    // Nothing ships unless every hole is Verified
    !(build is Built) || forall h in holes { h is Verified };

    // Respect concurrency cap on simultaneous LLM synthesis jobs
    count(h in holes where h is Synthesizing) <= max_parallel_holes;
}

// Pure compiler stages
fn parse(source: SourceTree) -> Result<Ast, Vec<Diagnostic>> implement;
fn load_modules(ast: Ast) -> Result<LoadedPackage, Vec<Diagnostic>> implement;
fn check_semantics(pkg: LoadedPackage) -> Result<Ir, Vec<Diagnostic>> implement;
fn model_check(ir: Ir) -> Result<ProofReport, Trace> implement;
fn codegen_rust(ir: Ir, opts: CodegenOptions) -> Scaffold implement;
fn codegen_rust_std(serde: bool) -> Scaffold implement;
fn codegen_python(ir: Ir) -> Scaffold implement;
fn inspect_json(ir: Ir) -> String implement;
fn verify_generated_sync(pkg: LoadedPackage, generated: Code) -> Result<(), Diagnostic> implement;
fn slice_ir(ir: Ir, id: HoleId) -> IrSlice implement;

// Non-blocking external synthesis & verification stages
async effect llm_synthesize(spec: HoleSpec, ctx: IrSlice, feedback: Option<Diagnostic>) -> Result<Code, Error> implement;
async effect verify_hole(scaffold: Scaffold, spec: HoleSpec, code: Code) -> Result<(), Diagnostic> implement;
async effect run_full_suite(scaffold: Scaffold, holes: Map<HoleId, HoleJob>) -> Result<ReleaseBundle, Vec<Diagnostic>> implement;
