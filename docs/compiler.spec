// Self-hosting specification of the spec-lang compiler and LLM hole-filling pipeline.

type Ir {
    machines: Map<Name, MachineDef>,
    systems: Map<Name, SystemDef>,
    effects: Map<Name, EffectSig>,
    holes: Map<HoleId, HoleSpec>,
}

type HoleSpec {
    id: HoleId,
    signature: FnSig,
    allowed_io: Set<EffectSig>,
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
}

fn parse(source: SourceTree) -> Result<Ast, Vec<Diagnostic>> implement;
fn check_semantics(ast: Ast) -> Result<Ir, Vec<Diagnostic>> implement;
fn model_check(ir: Ir) -> Result<ProofReport, Trace> implement;
fn codegen_rust(ir: Ir) -> Scaffold implement;
fn slice_ir(ir: Ir, id: HoleId) -> IrSlice implement;

effect llm_synthesize(spec: HoleSpec, ctx: IrSlice, feedback: Option<Diagnostic>) -> Result<Code, Error> implement;
effect verify_hole(scaffold: Scaffold, spec: HoleSpec, code: Code) -> Result<(), Diagnostic> implement;
effect run_full_suite(scaffold: Scaffold, holes: Map<HoleId, HoleJob>) -> Result<ReleaseBundle, Vec<Diagnostic>> implement;
