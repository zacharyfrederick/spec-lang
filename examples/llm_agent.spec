// Bounded LLM agent with monotonic step budget and human-in-the-loop approval.

type AgentTask {
    goal: String,
    max_steps: u32,
}

enum Agent {
    Idle
        -> Planning on ReceiveGoal,

    Planning { goal: String }
        -> Executing on PlanReady
        -> Failed on Impossible,

    Executing { step: u32, max_steps: u32 }
        -> Executing on StepComplete when step < max_steps
        -> AwaitingApproval on SensitiveAction
        -> Planning on Replan
        -> Completed on GoalAchieved
        -> Failed on StepBudgetExceeded when step >= max_steps,

    AwaitingApproval { action: String, step: u32, max_steps: u32 }
        -> Executing on Approve
        -> Planning on Deny,

    Completed { summary: String } -> !,
    Failed { error: String } -> !,
}

system AgentRunner {
    task: AgentTask,
    agent: Agent = Idle,
}

invariant Agent {
    Executing {
        max_steps > 0;
    }

    Executing -> Executing {
        next.step > prev.step;
        next.step <= next.max_steps;
    }
}

fn make_plan(goal: String, context: String) -> Result<Vec<String>, String> implement;
fn evaluate_goal(goal: String, output: String) -> bool implement;
effect execute_tool(tool_name: String, args_json: String) -> Result<String, String> implement;
