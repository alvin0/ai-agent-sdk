//! Two explicitly admitted workers, both results collected, then one lead answer.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Team, model_stream,
    team::{Limits, Task},
};

pub(super) struct Pair(Agent);

fn model(request: ModelRequest) -> impl futures_util::Stream<Item = Result<Chunk, Error>> + Send + 'static {
    let answer = if request.system.contains("worker 'alpha'") {
        "alpha"
    } else if request.system.contains("worker 'beta'") {
        "beta"
    } else {
        "word "
    };
    model_stream([
        Chunk::text_start(0),
        Chunk::delta(0, answer),
        Chunk::text_end(0, answer),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ])
}

fn task(name: &str) -> Task {
    Task {
        name: name.into(),
        task: "Read.".into(),
        ..Task::default()
    }
}

impl Pair {
    pub(super) fn new() -> Result<Self, Error> {
        let agent = Agent::builder("lead")
            .model("fixture", "gpt-6-luna")
            .instructions("Summarize.")
            .build()?;
        Ok(Self(agent))
    }

    pub(super) async fn measure(&self) -> Result<(), Error> {
        let session = || self.0.session().model_provider("fixture", model);
        let team = Team::builder(session(), session())
            .limits(Limits {
                workers: Some(2),
                ..Limits::default()
            })
            .open()?;
        let (a, b) = tokio::try_join!(team.spawn(task("alpha")), team.spawn(task("beta")))?;
        let (alpha, beta) = tokio::try_join!(a.result(), b.result())?;
        assert_eq!(alpha.text, "alpha");
        assert_eq!(beta.text, "beta");
        assert_eq!(team.run("Summarize.").await?.text, "word ");
        team.close().await
    }
}
