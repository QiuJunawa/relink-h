//! Fabric API 26.3 client facades: key mappings, screens, HUD/world rendering, renderers,
//! fluid rendering, model loading, shaders and sound.

/// `fabric-key-mapping-api-v1`: key bindings and polling.
pub mod key_mapping {
    pub use crate::input::*;
    use crate::*;

    #[inline]
    pub fn register(
        namespace: &str,
        path: &str,
        translation_key: &str,
        category: &str,
        default_key: u32,
    ) -> Result<KeyBindingId, GraftStatus> {
        KeyBinding::new(namespace, path, translation_key, category, default_key).register()
    }
}

/// `fabric-screen-api-v1`: client screens and screen lifecycle/input events.
pub mod screen {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct ScreenBuilder {
        entry: RegistryEntry,
    }

    impl ScreenBuilder {
        #[inline]
        pub fn new(namespace: &str, path: &str) -> Self {
            Self {
                entry: make_entry(
                    RegistryKind::Screen,
                    Ident::new(namespace, path),
                    Ident::empty(),
                ),
            }
        }

        #[inline]
        pub fn title(mut self, title: &str) -> Self {
            self.entry.text_len = fill_entry_text(&mut self.entry.text, title);
            self
        }

        #[inline]
        pub fn flags(mut self, flags: u32) -> Self {
            self.entry.flags = flags;
            self
        }

        #[inline]
        pub fn register(self) -> Result<(), GraftStatus> {
            check_ident(&self.entry.id)?;
            if self.entry.text_len as usize > ENTRY_TEXT_MAX {
                return Err(GraftStatus::InvalidArgument);
            }
            register_entry(&self.entry)
        }
    }

    #[inline]
    pub fn register(namespace: &str, path: &str, title: &str) -> Result<(), GraftStatus> {
        ScreenBuilder::new(namespace, path).title(title).register()
    }

    #[inline]
    pub fn open(screen: Ident, data: i64) -> Result<(), GraftStatus> {
        check_ident(&screen)?;
        let req = ScreenOpenRequest {
            screen,
            flags: 0,
            reserved: 0,
            data,
        };
        host_call_void(HostOp::ScreenOpen, &req)
    }

    #[inline]
    pub fn on_open(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ScreenOpen, priority, callback, user_data)
    }
    #[inline]
    pub fn on_close(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ScreenClose, priority, callback, user_data)
    }
    #[inline]
    pub fn on_render(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ScreenRender, priority, callback, user_data)
    }
    #[inline]
    pub fn on_key(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ScreenKey, priority, callback, user_data)
    }
    #[inline]
    pub fn on_mouse(
        priority: i32,
        callback: EventCallback,
        user_data: *mut core::ffi::c_void,
    ) -> Result<SubscriptionId, GraftStatus> {
        crate::event::subscribe(EventKind::ScreenMouse, priority, callback, user_data)
    }
}

/// `fabric-rendering-v1`: HUD elements, entity/block-entity renderers, colors, tooltip.
pub mod rendering {
    pub mod hud {
        use crate::*;

        #[derive(Clone, Copy)]
        pub struct HudElementBuilder {
            entry: RegistryEntry,
        }

        impl HudElementBuilder {
            #[inline]
            pub fn new(namespace: &str, path: &str) -> Self {
                Self {
                    entry: make_entry(
                        RegistryKind::HudElement,
                        Ident::new(namespace, path),
                        Ident::empty(),
                    ),
                }
            }

            #[inline]
            pub fn order(mut self, order: i32) -> Self {
                self.entry.priority = order;
                self
            }

            #[inline]
            pub fn anchor(mut self, anchor: u32) -> Self {
                self.entry.value = anchor as i64;
                self
            }

            #[inline]
            pub fn flags(mut self, flags: u32) -> Self {
                self.entry.flags = flags;
                self
            }

            #[inline]
            pub fn register(self) -> Result<(), GraftStatus> {
                check_ident(&self.entry.id)?;
                register_entry(&self.entry)
            }
        }

        #[inline]
        pub fn register(namespace: &str, path: &str, order: i32) -> Result<(), GraftStatus> {
            HudElementBuilder::new(namespace, path)
                .order(order)
                .register()
        }

        #[inline]
        pub fn on_render(
            priority: i32,
            callback: EventCallback,
            user_data: *mut core::ffi::c_void,
        ) -> Result<SubscriptionId, GraftStatus> {
            crate::event::subscribe(EventKind::HudRender, priority, callback, user_data)
        }
    }

    pub mod entity {
        use crate::*;

        #[inline]
        pub fn register_renderer(entity_type: Ident, flags: u32) -> Result<(), GraftStatus> {
            check_ident(&entity_type)?;
            let mut entry = make_entry(
                RegistryKind::EntityRenderer,
                entity_type,
                Ident::empty(),
            );
            entry.flags = flags;
            crate::register_entry(&entry)
        }
    }

    pub mod block_entity {
        use crate::*;

        #[inline]
        pub fn register_renderer(block_entity: Ident, flags: u32) -> Result<(), GraftStatus> {
            check_ident(&block_entity)?;
            let mut entry = make_entry(
                RegistryKind::BlockEntityRenderer,
                block_entity,
                Ident::empty(),
            );
            entry.flags = flags;
            crate::register_entry(&entry)
        }
    }

    pub mod color {
        use crate::*;

        #[inline]
        pub fn register_block_color(block: Ident, argb: u32) -> Result<(), GraftStatus> {
            check_ident(&block)?;
            let mut entry = make_entry(RegistryKind::BlockColor, block, Ident::empty());
            entry.value = argb as i64;
            crate::register_entry(&entry)
        }

        #[inline]
        pub fn register_color_resolver(id: Ident, flags: u32) -> Result<(), GraftStatus> {
            check_ident(&id)?;
            let mut entry = make_entry(RegistryKind::ColorResolver, id, Ident::empty());
            entry.flags = flags;
            crate::register_entry(&entry)
        }
    }

    pub mod world {
        use crate::*;

        #[inline]
        pub fn on_render(
            priority: i32,
            callback: EventCallback,
            user_data: *mut core::ffi::c_void,
        ) -> Result<SubscriptionId, GraftStatus> {
            crate::event::subscribe(EventKind::WorldRender, priority, callback, user_data)
        }
    }

    pub mod sprite {
        use crate::*;

        #[inline]
        pub fn register_source(id: Ident, flags: u32) -> Result<(), GraftStatus> {
            check_ident(&id)?;
            let mut entry = make_entry(RegistryKind::SpriteSource, id, Ident::empty());
            entry.flags = flags;
            crate::register_entry(&entry)
        }

        #[inline]
        pub fn register_atlas_source(id: Ident, flags: u32) -> Result<(), GraftStatus> {
            check_ident(&id)?;
            let mut entry = make_entry(RegistryKind::AtlasSource, id, Ident::empty());
            entry.flags = flags;
            crate::register_entry(&entry)
        }
    }
}

/// `fabric-renderer-api-v1` and `fabric-renderer-indigo`: custom renderers and mesh metadata.
pub mod renderer {
    use crate::*;

    #[derive(Clone, Copy)]
    pub struct MeshView {
        pub mesh: Ident,
        pub vertex_count: u32,
        pub flags: u32,
    }

    #[derive(Clone, Copy)]
    pub struct MutableMesh {
        pub id: Ident,
        pub capacity: u32,
        pub flags: u32,
    }

    pub trait Renderer {
        fn render(&self, mesh: &MeshView);
    }

    #[inline]
    pub fn register_block_renderer(block: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&block)?;
        let mut entry = make_entry(RegistryKind::BlockRenderer, block, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_item_renderer(item: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&item)?;
        let mut entry = make_entry(RegistryKind::ItemRenderer, item, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_pipeline(id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::RenderPipeline, id, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

/// `fabric-rendering-fluids-v1`: fluid render handlers.
pub mod rendering_fluids {
    use crate::*;

    #[inline]
    pub fn register_handler(fluid: Ident, tint_argb: u32, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&fluid)?;
        let mut entry = make_entry(RegistryKind::FluidRenderHandler, fluid, Ident::empty());
        entry.value = tint_argb as i64;
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

/// `fabric-model-loading-api-v1`: model modifiers and model layers.
pub mod model_loading {
    use crate::*;

    #[inline]
    pub fn register_modifier(id: Ident, priority: i32, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::ModelModifier, id, Ident::empty());
        entry.priority = priority;
        entry.flags = flags;
        crate::register_entry(&entry)
    }

    #[inline]
    pub fn register_layer(id: Ident, flags: u32) -> Result<(), GraftStatus> {
        check_ident(&id)?;
        let mut entry = make_entry(RegistryKind::ModelLayer, id, Ident::empty());
        entry.flags = flags;
        crate::register_entry(&entry)
    }
}

/// `fabric-sound-api-v1`: sound registration and playback.
pub mod sound {
    pub use crate::registry::sound::*;
    use crate::*;

    #[inline]
    pub fn register(namespace: &str, path: &str, volume: f32, pitch: f32) -> Result<(), GraftStatus> {
        SoundBuilder::new(namespace, path)
            .volume(volume)
            .pitch(pitch)
            .register()
    }

    #[inline]
    pub fn play(id: Ident, volume: f32, pitch: f32) -> Result<(), GraftStatus> {
        crate::audio::play(id, volume, pitch)
    }
}

/// `fabric-rendering-v1` shader registration (resource-pack level shader override metadata).
pub mod shader {
    use crate::*;

    #[inline]
    pub fn register(
        namespace: &str,
        path: &str,
        stage: u32,
        entry_point: &str,
    ) -> Result<(), GraftStatus> {
        let mut entry = make_entry(
            RegistryKind::Shader,
            Ident::new(namespace, path),
            Ident::empty(),
        );
        entry.value = stage as i64;
        entry.text_len = fill_entry_text(&mut entry.text, entry_point);
        if entry.text_len as usize > ENTRY_TEXT_MAX {
            return Err(GraftStatus::InvalidArgument);
        }
        crate::register_entry(&entry)
    }
}
