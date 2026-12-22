//! `zwp_text_input_v3`: programs say when a text field has the focus, and take text.
//! (Smithay's own version only talks to input method programs.)

use smithay::reexports::wayland_protocols::wp::text_input::zv3::server::zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3};
use smithay::reexports::wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::{self, ZwpTextInputV3};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

use crate::state::State;

struct Field {
    object: ZwpTextInputV3,
    /// How often the program committed; every `done` repeats it.
    serial: u32,
    pending: Option<bool>,
    enabled: bool,
}

#[derive(Default)]
pub struct TextInput {
    fields: Vec<Field>,
    focus: Option<WlSurface>,
}

impl TextInput {
    pub fn create_global(dh: &DisplayHandle) {
        dh.create_global::<State, ZwpTextInputManagerV3, ()>(1, ());
    }

    /// Whether a text field waits for text.
    pub fn active(&self) -> bool {
        self.field().is_some()
    }

    fn field(&self) -> Option<&Field> {
        let focus = self.focus.as_ref()?;
        self.fields
            .iter()
            .find(|f| f.enabled && f.object.id().same_client_as(&focus.id()))
    }

    /// The keyboard focus moved to `surface`.
    pub fn set_focus(&mut self, surface: Option<&WlSurface>) {
        if self.focus.as_ref() == surface {
            return;
        }
        let old = std::mem::replace(&mut self.focus, surface.cloned());
        for field in &mut self.fields {
            if let Some(old) = old
                .as_ref()
                .filter(|s| s.is_alive() && s.id().same_client_as(&field.object.id()))
            {
                field.object.leave(old);
                field.enabled = false;
            }
            if let Some(new) = surface.filter(|s| s.id().same_client_as(&field.object.id())) {
                field.object.enter(new);
            }
        }
    }

    pub fn commit(&self, text: &str) {
        if let Some(field) = self.field() {
            field.object.commit_string(Some(text.into()));
            field.object.done(field.serial);
        }
    }
}

impl GlobalDispatch<ZwpTextInputManagerV3, ()> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        manager: New<ZwpTextInputManagerV3>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(manager, ());
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwpTextInputManagerV3,
        request: zwp_text_input_manager_v3::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = request {
            let object = init.init(id, ());
            if let Some(focus) = state
                .text_input
                .focus
                .as_ref()
                .filter(|s| s.id().same_client_as(&object.id()))
            {
                object.enter(focus);
            }
            state.text_input.fields.push(Field {
                object,
                serial: 0,
                pending: None,
                enabled: false,
            });
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some(field) = state
            .text_input
            .fields
            .iter_mut()
            .find(|f| f.object == *object)
        else {
            return;
        };
        match request {
            zwp_text_input_v3::Request::Enable => field.pending = Some(true),
            zwp_text_input_v3::Request::Disable => field.pending = Some(false),
            zwp_text_input_v3::Request::Commit => {
                field.serial += 1;
                if let Some(enabled) = field.pending.take() {
                    field.enabled = enabled;
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _: smithay::reexports::wayland_server::backend::ClientId,
        object: &ZwpTextInputV3,
        _: &(),
    ) {
        state.text_input.fields.retain(|f| f.object != *object);
    }
}
