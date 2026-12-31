use crate::surface::command::SurfaceCommand;

const MAX_COMMANDS: usize = 4096;

pub trait SurfaceSink {
    fn apply(&mut self, command: &SurfaceCommand);

    fn flush(&mut self) -> bool;
}

#[derive(Default)]
pub struct SurfaceSession {
    commands: Vec<SurfaceCommand>,
    sink: Option<Box<dyn SurfaceSink>>,
    recorded: u64,
    flushes: u64,
}

impl SurfaceSession {
    pub fn set_sink(&mut self, sink: Box<dyn SurfaceSink>) {
        self.sink = Some(sink);
    }

    pub fn record(&mut self, command: SurfaceCommand) {
        if let Some(sink) = self.sink.as_mut() {
            sink.apply(&command);
        }
        if self.commands.len() >= MAX_COMMANDS {
            self.commands.remove(0);
        }
        self.commands.push(command);
        self.recorded = self.recorded.wrapping_add(1);
    }

    pub fn begin_tick(&mut self) {
        self.commands.clear();
    }

    pub fn end_tick(&mut self) {
        if self.sink.as_mut().is_some_and(|sink| sink.flush()) {
            self.flushes = self.flushes.wrapping_add(1);
        }
    }

    pub fn commands(&self) -> &[SurfaceCommand] {
        &self.commands
    }

    pub fn recorded(&self) -> u64 {
        self.recorded
    }

    pub fn flushes(&self) -> u64 {
        self.flushes
    }
}
