use pumpkin_plugin_api::events::{EventHandler, EventPriority};
use pumpkin_plugin_api::{Context, EventKind, EventRef};

pub fn register_blocking<E: EventKind + 'static>(ctx: &Context, handler: impl EventHandler<E>) {
    ctx.register_event_handler::<E, _>(handler, EventPriority::Highest, true);
}

pub fn register_observer<E: EventKind + 'static>(ctx: &Context, handler: impl EventHandler<E>) {
    ctx.register_event_handler::<E, _>(handler, EventPriority::Lowest, false);
}

pub fn read_event<E: EventKind>(event: &EventRef<'_, E>) -> Option<E> {
    event
        .get()
        .inspect_err(|e| {
            tracing::error!("LandClaim could not read a {:?} event: {e}", E::EVENT_TYPE);
        })
        .ok()
}

pub fn write_event<E: EventKind>(event: &EventRef<'_, E>, data: E) {
    if let Err(e) = event.set(data) {
        tracing::error!(
            "LandClaim could not change a {:?} event: {e}",
            E::EVENT_TYPE
        );
    }
}
