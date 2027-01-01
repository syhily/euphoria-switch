use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tier {
    pub(crate) name: &'static str,

    pub(crate) dialogue_lines: u32,

    pub(crate) skip: Duration,

    pub(crate) config_toggles: u32,

    pub(crate) saveload_cycles: u32,

    pub(crate) backlog_toggles: u32,

    pub(crate) cg_cycles: u32,

    pub(crate) movie_plays: u32,

    pub(crate) title_returns: u32,

    pub(crate) lifecycle_cycles: u32,

    pub(crate) mixed: Duration,

    pub(crate) scenario_cap: Duration,

    pub(crate) warmup: Duration,
}

const SECONDS_PER_LINE: f64 = 4.0;
const SECONDS_PER_CONFIG: f64 = 9.0;
const SECONDS_PER_SAVELOAD: f64 = 10.0;
const SECONDS_PER_BACKLOG: f64 = 2.5;
const SECONDS_PER_CG: f64 = 17.0;
const SECONDS_PER_MOVIE: f64 = 25.0;
const SECONDS_PER_TITLE_RETURN: f64 = 21.0;
const SECONDS_PER_LIFECYCLE: f64 = 12.0;

impl Tier {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        let tier = match name {
            "smoke" => Self {
                name: "smoke",
                dialogue_lines: 40,
                skip: Duration::from_secs(45),
                config_toggles: 8,
                saveload_cycles: 5,
                backlog_toggles: 5,
                cg_cycles: 8,
                movie_plays: 1,
                title_returns: 3,
                lifecycle_cycles: 3,
                mixed: Duration::from_secs(60),
                scenario_cap: Duration::from_secs(300),
                warmup: Duration::from_secs(20),
            },
            "soak" => Self {
                name: "soak",
                dialogue_lines: 300,
                skip: Duration::from_secs(15 * 60),
                config_toggles: 60,
                saveload_cycles: 40,
                backlog_toggles: 40,
                cg_cycles: 120,
                movie_plays: 5,
                title_returns: 20,
                lifecycle_cycles: 10,
                mixed: Duration::from_secs(30 * 60),
                scenario_cap: Duration::from_secs(45 * 60),
                warmup: Duration::from_secs(60),
            },
            "overnight" => Self {
                name: "overnight",
                dialogue_lines: 1200,
                skip: Duration::from_secs(30 * 60),
                config_toggles: 200,
                saveload_cycles: 100,
                backlog_toggles: 100,
                cg_cycles: 500,
                movie_plays: 30,
                title_returns: 50,
                lifecycle_cycles: 20,
                mixed: Duration::from_secs(150 * 60),
                scenario_cap: Duration::from_secs(120 * 60),
                warmup: Duration::from_secs(120),
            },
            _ => return None,
        };
        Some(tier)
    }

    pub(crate) fn budget(&self) -> Duration {
        Duration::from_secs_f64(
            f64::from(self.dialogue_lines) * SECONDS_PER_LINE
                + self.skip.as_secs_f64()
                + f64::from(self.config_toggles) * SECONDS_PER_CONFIG
                + f64::from(self.saveload_cycles) * SECONDS_PER_SAVELOAD
                + f64::from(self.backlog_toggles) * SECONDS_PER_BACKLOG
                + f64::from(self.cg_cycles) * SECONDS_PER_CG
                + f64::from(self.movie_plays) * SECONDS_PER_MOVIE
                + f64::from(self.title_returns) * SECONDS_PER_TITLE_RETURN
                + f64::from(self.lifecycle_cycles) * SECONDS_PER_LIFECYCLE
                + self.mixed.as_secs_f64(),
        )
    }

    pub(crate) fn scaled(self, factor: f64) -> Self {
        let count = |n: u32| ((f64::from(n) * factor).ceil() as u32).max(1);
        let time = |d: Duration| d.mul_f64(factor).max(Duration::from_secs(1));
        Self {
            dialogue_lines: count(self.dialogue_lines),
            skip: time(self.skip),
            config_toggles: count(self.config_toggles),
            saveload_cycles: count(self.saveload_cycles),
            backlog_toggles: count(self.backlog_toggles),
            cg_cycles: count(self.cg_cycles),
            movie_plays: count(self.movie_plays),
            title_returns: count(self.title_returns),
            lifecycle_cycles: count(self.lifecycle_cycles),
            mixed: time(self.mixed),
            scenario_cap: time(self.scenario_cap),
            warmup: self.warmup,
            ..self
        }
    }
}
