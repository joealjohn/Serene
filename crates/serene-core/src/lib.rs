//! What Serene understands and the rules it follows. No Windows code here, so
//! every rule can be tested without touching a real screen.
pub mod address;
pub mod assist;
pub mod command;
pub mod control;
pub mod memory;
pub mod focus;
pub mod heard;
pub mod listen;
pub mod names;
pub mod notes;
pub mod parts;
pub mod pick;
pub mod pilot;
pub mod plain;
pub mod review;
pub mod run;
pub mod site;
pub mod spoken;

pub use assist::{assist, locate, unclear, wants_closing, wants_key, wants_typing, Brain, Item, Move, Picture, Turn, View};
pub use command::{names_an_app, no_names, parse, repeat, whole_command, Chord, ClickKind, Command, Frame, Key};
pub use control::{Control, Halt, Phase};
pub use notes::{Every, Level, Pc};
pub use pick::shares_a_word;
pub use pilot::{keeps, may_close, others, pilot, went_on, Act, ALL_STAY, HELD, Crew, Effect, Pilot, Seen, Step, Thing, Want, ALOUD, MOST_STEPS};
pub use review::{AskMode, Question};
pub use run::{finish, run, Desktop, Event, Found, Rect, Tab, Timing, Window};
