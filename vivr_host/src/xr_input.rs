//! The Touch controllers through OpenXR actions: made once per instance ([`Input::new`]),
//! attached to each session ([`Input::attach`]), read every headset frame ([`Input::read`]),
//! and the game's rumble played on them ([`Input::vibrate`]). Where each controller is (its grip
//! pose) comes from a pose action: a space per hand and session ([`Input::spaces`]), located
//! every frame ([`Input::locate`]).

use std::ffi::CStr;
use std::time::{Duration, Instant};

use openxr_sys as xr;
use xr::Handle as _;

use super::{check, fixed_name, Api};
use crate::log;
use crate::padmap::Touch;

const PROFILE: &CStr = c"/interaction_profiles/oculus/touch_controller";

pub(super) struct Input {
    set: xr::ActionSet,
    hands: [xr::Path; 2],
    stick: xr::Action,
    trigger: xr::Action,
    grip: xr::Action,
    stick_click: xr::Action,
    a: xr::Action,
    b: xr::Action,
    x: xr::Action,
    y: xr::Action,
    menu: xr::Action,
    haptic: xr::Action,
    pose: xr::Action,
    /// Where the controller points (0.5.151, laser.rs).
    aim: xr::Action,
    /// Touches (capacitive), for the fingers and the menu: none when the runtime refused them.
    touches: Option<Touches>,
}

/// The touch sensors' actions (per hand where both hands have one).
#[derive(Clone, Copy)]
struct Touches {
    trigger: xr::Action,
    stick: xr::Action,
    rest: xr::Action,
    a: xr::Action,
    b: xr::Action,
    x: xr::Action,
    y: xr::Action,
}

/// What is remembered of the rumble sent to each hand.
#[derive(Clone, Copy)]
pub(super) struct Buzz {
    amplitude: f32,
    at: Instant,
}

impl Buzz {
    pub(super) fn new() -> [Buzz; 2] {
        [Buzz {
            amplitude: 0.0,
            at: Instant::now(),
        }; 2]
    }
}

/// A rumble sent lasts this long; it is sent again before it ends while the game asks for it.
const BUZZ_LENGTH: Duration = Duration::from_millis(100);
const BUZZ_AGAIN: Duration = Duration::from_millis(60);
static HAPTIC_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe fn path(api: &Api, text: &CStr) -> Result<xr::Path, String> {
    let mut p = xr::Path::NULL;
    check(
        &format!("xrStringToPath({})", text.to_string_lossy()),
        (api.string_to_path)(api.instance, text.as_ptr(), &mut p),
    )?;
    Ok(p)
}

impl Input {
    /// The action set, its actions and the bindings the game suggests for the Touch controllers.
    pub(super) unsafe fn new(api: &Api) -> Result<Input, String> {
        let info = xr::ActionSetCreateInfo {
            ty: xr::StructureType::ACTION_SET_CREATE_INFO,
            next: std::ptr::null(),
            action_set_name: fixed_name("gamepad"),
            localized_action_set_name: fixed_name("Mando del juego"),
            priority: 0,
        };
        let mut set = xr::ActionSet::NULL;
        check(
            "xrCreateActionSet",
            (api.create_action_set)(api.instance, &info, &mut set),
        )?;
        // From here a failure destroys the set (and its actions with it).
        let made = Self::fill(api, set);
        if made.is_err() {
            (api.destroy_action_set)(set);
        }
        made
    }

    unsafe fn fill(api: &Api, set: xr::ActionSet) -> Result<Input, String> {
        let hands = [
            path(api, c"/user/hand/left")?,
            path(api, c"/user/hand/right")?,
        ];
        let action = |name: &str,
                      label: &str,
                      kind: xr::ActionType,
                      both: bool|
         -> Result<xr::Action, String> {
            let info = xr::ActionCreateInfo {
                ty: xr::StructureType::ACTION_CREATE_INFO,
                next: std::ptr::null(),
                action_name: fixed_name(name),
                action_type: kind,
                count_subaction_paths: if both { 2 } else { 0 },
                subaction_paths: if both {
                    hands.as_ptr()
                } else {
                    std::ptr::null()
                },
                localized_action_name: fixed_name(label),
            };
            let mut a = xr::Action::NULL;
            check(
                &format!("xrCreateAction({name})"),
                (api.create_action)(set, &info, &mut a),
            )?;
            Ok(a)
        };
        let input = Input {
            set,
            hands,
            stick: action("stick", "Palanca", xr::ActionType::VECTOR2F_INPUT, true)?,
            trigger: action("trigger", "Gatillo", xr::ActionType::FLOAT_INPUT, true)?,
            grip: action("grip", "Agarre", xr::ActionType::FLOAT_INPUT, true)?,
            stick_click: action(
                "stick_click",
                "Pulsar palanca",
                xr::ActionType::BOOLEAN_INPUT,
                true,
            )?,
            a: action("a", "A", xr::ActionType::BOOLEAN_INPUT, false)?,
            b: action("b", "B", xr::ActionType::BOOLEAN_INPUT, false)?,
            x: action("x", "X", xr::ActionType::BOOLEAN_INPUT, false)?,
            y: action("y", "Y", xr::ActionType::BOOLEAN_INPUT, false)?,
            menu: action("menu", "Menu", xr::ActionType::BOOLEAN_INPUT, false)?,
            haptic: action(
                "rumble",
                "Vibracion",
                xr::ActionType::VIBRATION_OUTPUT,
                true,
            )?,
            pose: action(
                "hand_pose",
                "Posicion de la mano",
                xr::ActionType::POSE_INPUT,
                true,
            )?,
            aim: action(
                "aim_pose",
                "Hacia donde apunta la mano",
                xr::ActionType::POSE_INPUT,
                true,
            )?,
            touches: Some(Touches {
                trigger: action(
                    "touch_trigger",
                    "Toca el gatillo",
                    xr::ActionType::BOOLEAN_INPUT,
                    true,
                )?,
                stick: action(
                    "touch_stick",
                    "Toca la palanca",
                    xr::ActionType::BOOLEAN_INPUT,
                    true,
                )?,
                rest: action(
                    "touch_rest",
                    "Toca el reposapulgar",
                    xr::ActionType::BOOLEAN_INPUT,
                    true,
                )?,
                a: action("touch_a", "Toca A", xr::ActionType::BOOLEAN_INPUT, false)?,
                b: action("touch_b", "Toca B", xr::ActionType::BOOLEAN_INPUT, false)?,
                x: action("touch_x", "Toca X", xr::ActionType::BOOLEAN_INPUT, false)?,
                y: action("touch_y", "Toca Y", xr::ActionType::BOOLEAN_INPUT, false)?,
            }),
        };
        let mut input = input;
        let mut bindings = Vec::new();
        for (action, binding) in [
            (input.stick, c"/user/hand/left/input/thumbstick"),
            (input.stick, c"/user/hand/right/input/thumbstick"),
            (input.trigger, c"/user/hand/left/input/trigger/value"),
            (input.trigger, c"/user/hand/right/input/trigger/value"),
            (input.grip, c"/user/hand/left/input/squeeze/value"),
            (input.grip, c"/user/hand/right/input/squeeze/value"),
            (input.stick_click, c"/user/hand/left/input/thumbstick/click"),
            (
                input.stick_click,
                c"/user/hand/right/input/thumbstick/click",
            ),
            (input.a, c"/user/hand/right/input/a/click"),
            (input.b, c"/user/hand/right/input/b/click"),
            (input.x, c"/user/hand/left/input/x/click"),
            (input.y, c"/user/hand/left/input/y/click"),
            (input.menu, c"/user/hand/left/input/menu/click"),
            (input.haptic, c"/user/hand/left/output/haptic"),
            (input.haptic, c"/user/hand/right/output/haptic"),
            (input.pose, c"/user/hand/left/input/grip/pose"),
            (input.pose, c"/user/hand/right/input/grip/pose"),
            (input.aim, c"/user/hand/left/input/aim/pose"),
            (input.aim, c"/user/hand/right/input/aim/pose"),
        ] {
            bindings.push(xr::ActionSuggestedBinding {
                action,
                binding: path(api, binding)?,
            });
        }
        // The touches go in the same list; a runtime that refuses them gets the list without them
        // (the controllers then work as before, and the fingers follow the trigger and grip only).
        let plain = bindings.len();
        if let Some(t) = input.touches {
            for (action, binding) in [
                (t.trigger, c"/user/hand/left/input/trigger/touch"),
                (t.trigger, c"/user/hand/right/input/trigger/touch"),
                (t.stick, c"/user/hand/left/input/thumbstick/touch"),
                (t.stick, c"/user/hand/right/input/thumbstick/touch"),
                (t.rest, c"/user/hand/left/input/thumbrest/touch"),
                (t.rest, c"/user/hand/right/input/thumbrest/touch"),
                (t.a, c"/user/hand/right/input/a/touch"),
                (t.b, c"/user/hand/right/input/b/touch"),
                (t.x, c"/user/hand/left/input/x/touch"),
                (t.y, c"/user/hand/left/input/y/touch"),
            ] {
                bindings.push(xr::ActionSuggestedBinding {
                    action,
                    binding: path(api, binding)?,
                });
            }
        }
        let profile = path(api, PROFILE)?;
        let suggest = |list: &[xr::ActionSuggestedBinding]| {
            let suggested = xr::InteractionProfileSuggestedBinding {
                ty: xr::StructureType::INTERACTION_PROFILE_SUGGESTED_BINDING,
                next: std::ptr::null(),
                interaction_profile: profile,
                count_suggested_bindings: list.len() as u32,
                suggested_bindings: list.as_ptr(),
            };
            check(
                "xrSuggestInteractionProfileBindings(oculus/touch_controller)",
                (api.suggest_interaction_profile_bindings)(api.instance, &suggested),
            )
        };
        if let Err(e) = suggest(&bindings) {
            if input.touches.is_none() {
                return Err(e);
            }
            log!("headset: the runtime refused the controllers' touches ({e}); without them the fingers follow only the trigger and the grip");
            input.touches = None;
            suggest(&bindings[..plain])?;
        } else if input.touches.is_some() {
            log!("headset: the controllers' touches are bound (fingers and menu)");
        }
        Ok(input)
    }

    pub(super) unsafe fn destroy(&self, api: &Api) {
        (api.destroy_action_set)(self.set);
    }

    /// Before the session's first frame.
    pub(super) unsafe fn attach(&self, api: &Api, session: xr::Session) -> Result<(), String> {
        let info = xr::SessionActionSetsAttachInfo {
            ty: xr::StructureType::SESSION_ACTION_SETS_ATTACH_INFO,
            next: std::ptr::null(),
            count_action_sets: 1,
            action_sets: &self.set,
        };
        check(
            "xrAttachSessionActionSets",
            (api.attach_session_action_sets)(session, &info),
        )
        .map(|_| ())
    }

    /// A space per hand (left, right) that follows the controller's grip, for this session. The
    /// session destroys them with itself; [`destroy_space`](Api) may do it sooner.
    pub(super) unsafe fn spaces(
        &self,
        api: &Api,
        session: xr::Session,
    ) -> Result<[xr::Space; 2], String> {
        self.spaces_of(self.pose, api, session)
    }

    /// The same for where each points.
    pub(super) unsafe fn aim_spaces(
        &self,
        api: &Api,
        session: xr::Session,
    ) -> Result<[xr::Space; 2], String> {
        self.spaces_of(self.aim, api, session)
    }

    unsafe fn spaces_of(
        &self,
        action: xr::Action,
        api: &Api,
        session: xr::Session,
    ) -> Result<[xr::Space; 2], String> {
        let mut out = [xr::Space::NULL; 2];
        for (i, hand) in self.hands.iter().enumerate() {
            let info = xr::ActionSpaceCreateInfo {
                ty: xr::StructureType::ACTION_SPACE_CREATE_INFO,
                next: std::ptr::null(),
                action,
                subaction_path: *hand,
                pose_in_action_space: super::IDENTITY,
            };
            if let Err(e) = check(
                "xrCreateActionSpace",
                (api.create_action_space)(session, &info, &mut out[i]),
            ) {
                for space in out {
                    if space != xr::Space::NULL {
                        (api.destroy_space)(space);
                    }
                }
                return Err(e);
            }
        }
        Ok(out)
    }

    /// Where the two controllers are at `time`, in `base` (after [`Input::read`] in the same
    /// frame). A hand the runtime cannot place has no flags.
    pub(super) unsafe fn locate(
        &self,
        api: &Api,
        spaces: &[xr::Space; 2],
        base: xr::Space,
        time: xr::Time,
    ) -> [crate::shm::Hand; 2] {
        use crate::shm::{Hand, HAND_ORIENTATION, HAND_POSITION, HAND_TRACKED};
        let mut out = [Hand::default(); 2];
        for (i, space) in spaces.iter().enumerate() {
            let mut location = xr::SpaceLocation {
                ty: xr::StructureType::SPACE_LOCATION,
                next: std::ptr::null_mut(),
                location_flags: xr::SpaceLocationFlags::EMPTY,
                pose: super::IDENTITY,
            };
            if (api.locate_space)(*space, base, time, &mut location).into_raw() < 0 {
                continue;
            }
            let flags = location.location_flags.into_raw();
            let has = |f: xr::SpaceLocationFlags| flags & f.into_raw() != 0;
            let pose = super::from_xr(location.pose);
            let oriented =
                has(xr::SpaceLocationFlags::ORIENTATION_VALID) && crate::math::is_unit(pose.q);
            let placed =
                has(xr::SpaceLocationFlags::POSITION_VALID) && pose.p.iter().all(|v| v.is_finite());
            if !oriented {
                continue;
            }
            let mut f = HAND_ORIENTATION;
            if placed {
                f |= HAND_POSITION;
            }
            if has(xr::SpaceLocationFlags::ORIENTATION_TRACKED)
                && has(xr::SpaceLocationFlags::POSITION_TRACKED)
            {
                f |= HAND_TRACKED;
            }
            out[i] = Hand {
                flags: f,
                orient: pose.q,
                pos: if placed { pose.p } else { [0.0; 3] },
                trigger: 0.0,
                grip: 0.0,
                buttons: 0,
            };
        }
        out
    }

    /// The interaction profile the runtime uses for the left hand ("" while none).
    pub(super) unsafe fn profile(&self, api: &Api, session: xr::Session) -> String {
        let mut state = xr::InteractionProfileState {
            ty: xr::StructureType::INTERACTION_PROFILE_STATE,
            next: std::ptr::null_mut(),
            interaction_profile: xr::Path::NULL,
        };
        if (api.get_current_interaction_profile)(session, self.hands[0], &mut state).into_raw() < 0
            || state.interaction_profile == xr::Path::NULL
        {
            return String::new();
        }
        let mut buf = [0 as std::ffi::c_char; xr::MAX_PATH_LENGTH];
        let mut n = 0u32;
        if (api.path_to_string)(
            api.instance,
            state.interaction_profile,
            buf.len() as u32,
            &mut n,
            buf.as_mut_ptr(),
        )
        .into_raw()
            < 0
        {
            return "?".into();
        }
        super::c_name(&buf)
    }

    /// What the controllers say now; `None` while the runtime gives them to no one (the session
    /// is not in front, or the controllers are off). Call once per frame, focused or not.
    pub(super) unsafe fn read(
        &self,
        api: &Api,
        session: xr::Session,
    ) -> Result<Option<Touch>, String> {
        let active = xr::ActiveActionSet {
            action_set: self.set,
            subaction_path: xr::Path::NULL,
        };
        let info = xr::ActionsSyncInfo {
            ty: xr::StructureType::ACTIONS_SYNC_INFO,
            next: std::ptr::null(),
            count_active_action_sets: 1,
            active_action_sets: &active,
        };
        if check("xrSyncActions", (api.sync_actions)(session, &info))?
            == xr::Result::SESSION_NOT_FOCUSED
        {
            return Ok(None);
        }
        let get = |action: xr::Action, hand: xr::Path| xr::ActionStateGetInfo {
            ty: xr::StructureType::ACTION_STATE_GET_INFO,
            next: std::ptr::null(),
            action,
            subaction_path: hand,
        };
        let mut any = false;
        let mut boolean = |action: xr::Action, hand: xr::Path| -> Result<bool, String> {
            let mut s = xr::ActionStateBoolean {
                ty: xr::StructureType::ACTION_STATE_BOOLEAN,
                next: std::ptr::null_mut(),
                current_state: xr::FALSE,
                changed_since_last_sync: xr::FALSE,
                last_change_time: xr::Time::from_nanos(0),
                is_active: xr::FALSE,
            };
            check(
                "xrGetActionStateBoolean",
                (api.get_action_state_boolean)(session, &get(action, hand), &mut s),
            )?;
            any |= bool::from(s.is_active);
            Ok(bool::from(s.is_active) && bool::from(s.current_state))
        };
        let [left, right] = self.hands;
        let none = xr::Path::NULL;
        let (a, b, x, y, menu) = (
            boolean(self.a, none)?,
            boolean(self.b, none)?,
            boolean(self.x, none)?,
            boolean(self.y, none)?,
            boolean(self.menu, none)?,
        );
        let (left_click, right_click) = (
            boolean(self.stick_click, left)?,
            boolean(self.stick_click, right)?,
        );
        // The buttons' bits per hand (shm.rs `BTN_*`): pressed, then touched.
        use crate::shm::{
            BTN_FACE1, BTN_FACE2, BTN_MENU, BTN_STICK, TOUCH_FACE1, TOUCH_FACE2, TOUCH_REST,
            TOUCH_STICK, TOUCH_TRIGGER,
        };
        let bit = |on: bool, b: u32| if on { b } else { 0 };
        let mut buttons = [
            bit(x, BTN_FACE1)
                | bit(y, BTN_FACE2)
                | bit(left_click, BTN_STICK)
                | bit(menu, BTN_MENU),
            bit(a, BTN_FACE1) | bit(b, BTN_FACE2) | bit(right_click, BTN_STICK),
        ];
        if let Some(t) = self.touches {
            for (i, hand) in [left, right].into_iter().enumerate() {
                buttons[i] |= bit(boolean(t.trigger, hand)?, TOUCH_TRIGGER)
                    | bit(boolean(t.stick, hand)?, TOUCH_STICK)
                    | bit(boolean(t.rest, hand)?, TOUCH_REST);
            }
            buttons[0] |=
                bit(boolean(t.x, none)?, TOUCH_FACE1) | bit(boolean(t.y, none)?, TOUCH_FACE2);
            buttons[1] |=
                bit(boolean(t.a, none)?, TOUCH_FACE1) | bit(boolean(t.b, none)?, TOUCH_FACE2);
        }
        let mut float = |action: xr::Action, hand: xr::Path| -> Result<f32, String> {
            let mut s = xr::ActionStateFloat {
                ty: xr::StructureType::ACTION_STATE_FLOAT,
                next: std::ptr::null_mut(),
                current_state: 0.0,
                changed_since_last_sync: xr::FALSE,
                last_change_time: xr::Time::from_nanos(0),
                is_active: xr::FALSE,
            };
            check(
                "xrGetActionStateFloat",
                (api.get_action_state_float)(session, &get(action, hand), &mut s),
            )?;
            any |= bool::from(s.is_active);
            Ok(if bool::from(s.is_active) {
                s.current_state
            } else {
                0.0
            })
        };
        let (left_trigger, right_trigger) =
            (float(self.trigger, left)?, float(self.trigger, right)?);
        let (left_grip, right_grip) = (float(self.grip, left)?, float(self.grip, right)?);
        let mut vector = |hand: xr::Path| -> Result<[f32; 2], String> {
            let mut s = xr::ActionStateVector2f {
                ty: xr::StructureType::ACTION_STATE_VECTOR2F,
                next: std::ptr::null_mut(),
                current_state: xr::Vector2f { x: 0.0, y: 0.0 },
                changed_since_last_sync: xr::FALSE,
                last_change_time: xr::Time::from_nanos(0),
                is_active: xr::FALSE,
            };
            check(
                "xrGetActionStateVector2f",
                (api.get_action_state_vector2f)(session, &get(self.stick, hand), &mut s),
            )?;
            any |= bool::from(s.is_active);
            Ok(if bool::from(s.is_active) {
                [s.current_state.x, s.current_state.y]
            } else {
                [0.0; 2]
            })
        };
        let (left_stick, right_stick) = (vector(left)?, vector(right)?);
        Ok(any.then_some(Touch {
            left_stick,
            right_stick,
            left_trigger,
            right_trigger,
            left_grip,
            right_grip,
            a,
            b,
            x,
            y,
            menu,
            left_click,
            right_click,
            left_free: false,
            at_belt: false,
            pickup: false,
            easy: Default::default(),
            buttons,
        }))
    }

    /// Plays `strength` (0 to 1, left hand then right) on the controllers. Failures are ignored:
    /// a rumble that does not happen breaks nothing.
    pub(super) unsafe fn vibrate(
        &self,
        api: &Api,
        session: xr::Session,
        strength: [f32; 2],
        sent: &mut [Buzz; 2],
    ) {
        let now = Instant::now();
        for (i, hand) in self.hands.iter().enumerate() {
            let amplitude = if strength[i].is_finite() {
                strength[i].clamp(0.0, 1.0)
            } else {
                0.0
            };
            let info = xr::HapticActionInfo {
                ty: xr::StructureType::HAPTIC_ACTION_INFO,
                next: std::ptr::null(),
                action: self.haptic,
                subaction_path: *hand,
            };
            let last = sent[i];
            if amplitude < 0.02 {
                if last.amplitude > 0.0 {
                    (api.stop_haptic_feedback)(session, &info);
                    sent[i] = Buzz {
                        amplitude: 0.0,
                        at: now,
                    };
                }
                continue;
            }
            if (amplitude - last.amplitude).abs() < 0.03 && now.duration_since(last.at) < BUZZ_AGAIN
            {
                continue;
            }
            let buzz = xr::HapticVibration {
                ty: xr::StructureType::HAPTIC_VIBRATION,
                next: std::ptr::null(),
                duration: xr::Duration::from_nanos(BUZZ_LENGTH.as_nanos() as i64),
                frequency: xr::FREQUENCY_UNSPECIFIED,
                amplitude,
            };
            let r = (api.apply_haptic_feedback)(
                session,
                &info,
                (&buzz as *const xr::HapticVibration).cast(),
            );
            if r.into_raw() < 0 && !HAPTIC_FAILED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log!("headset: xrApplyHapticFeedback: {r:?} (said once: the controllers will not rumble)");
            }
            sent[i] = Buzz { amplitude, at: now };
        }
    }
}
