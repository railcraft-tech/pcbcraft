mod component;
mod connection;
mod direct;
mod graph;
pub mod pins;
pub mod roles;

pub use component::Component;
pub use connection::{star, Connection, Pin};
pub use direct::direct_connections;
pub use graph::{copper_net, CopperNet, NetGraph};
