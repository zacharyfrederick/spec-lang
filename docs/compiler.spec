// Self-hosting specification of the spec-lang compiler and LLM hole-filling pipeline.

type Ir {
    machines: Map<Name, MachineDef>,
    systems: Map<Name, SystemDef>,
    effects: Map<Name, EffectSig>,
    holes: Map<HoleId, HoleSpec>,
    envs: Map<Name, EnvBinding>,
}

type HoleSpec {
    id: HoleId,
    signature: FnSig,
    allowed_io: Set<EffectSig>,
    target: Location,
    invariants: Vec<InvariantId>,
}

enum HoleJob {
    Unfilled { spec: HoleSpec }
        -> Synthesizing on Start,

    Synthesizing { spec: HoleSpec, attempt: u8, feedback: Option<Diagnostic> }
        -> Checking on CandidateReady
        -> NeedsHuman on ModelError,

    Checking { spec: HoleSpec, code: Code, attempt: u8 }
        -> Verified on ChecksPassed
        -> Synthesizing on ChecksFailed when attempt < MAX_ATTEMPTS
        -> NeedsHuman on ChecksFailed when attempt >= MAX_ATTEMPTS,

    Verified { spec: HoleSpec, code: Code }
        -> Unfilled on SpecChanged,

    NeedsHuman { spec: HoleSpec, reason: Error }
        -> Checking on HumanOverride,
}

@server
@persist
enum Build {
    Idle
        -> Parsing on Compile,

    Parsing { source: SourceTree }
        -> Checking on ParseOk
        -> Failed on ParseErr,

    Checking { ast: Ast }
        -> Verifying on CheckOk
        -> Failed on CheckErr,

    Verifying { ir: Ir }
        -> Scaffolding on VerifyOk
        -> Failed on InvariantViolated,

    Scaffolding { ir: Ir, proofs: ProofReport }
        -> FillingHoles on ScaffoldOk,

    FillingHoles { ir: Ir, scaffold: Scaffold }
        -> FinalTesting on AllHolesVerified
        -> BlockedOnHuman on HoleNeedsHuman,

    FinalTesting { ir: Ir, scaffold: Scaffold }
        -> Built on SuitePassed
        -> Failed on SuiteFailed,

    BlockedOnHuman { ir: Ir }
        -> FillingHoles on HumanResolved,

    Built { artifact: ReleaseBundle, ir: Ir }
        -> Idle on Reset,

    Failed
        -> Idle on Reset,
}

system SpecCompiler {
    build: Build = Idle,
    holes: Map<HoleId, HoleJob>,
    env: Environment,
}

rule SpecCompiler {
    build enters Parsing => parse;
    build enters Checking => check_semantics_and_topology;
    build enters Verifying => model_check;
    build enters Scaffolding => codegen_rust_and_tests;
    build enters FillingHoles => start_unfilled_holes;
    build enters FinalTesting => run_full_suite;
}

invariant SpecCompiler {
    build == Built => all_holes_verified;
    env == Production => no_unverified_invariants;
}

fn parse(source: SourceTree) -> Result<Ast, Vec<Diagnostic>> implement;
fn check_semantics_and_topology(ast: Ast) -> Result<Ir, Vec<Diagnostic>> implement;
fn model_check(ir: Ir) -> Result<ProofReport, Trace> implement;
fn codegen_rust_and_tests(ir: Ir) -> Scaffold implement;
fn slice_ir(ir: Ir, id: HoleId) -> IrSlice implement;

effect llm_synthesize(spec: HoleSpec, ctx: IrSlice, feedback: Option<Diagnostic>) -> Result<Code, Error> implement;
effect verify_hole(scaffold: Scaffold, spec: HoleSpec, code: Code) -> Result<(), Diagnostic> implement;
effect run_full_suite(scaffold: Scaffold, holes: Map<HoleId, HoleJob>) -> Result<ReleaseBundle, Vec<Diagnostic>> implement;
