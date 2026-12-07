//! Run the trusted, built-in v1 authority. User releases supply only JSON
//! inputs. No activity source, native modules, filesystem or network API is
//! ever registered in the embedded interpreter.
use rquickjs::{Context, Function, Module, Runtime};
use serde_json::Value;

use super::Manifest;
use crate::{http::ApiError, values::Id};

pub(super) struct Authority {
    context: Context,
}
const ROOM: &str = include_str!("../../../../../sdk/dev/room.js");

impl Authority {
    pub fn new(manifest: &Manifest) -> Result<Self, ApiError> {
        let runtime = Runtime::new().map_err(ApiError::internal)?;
        runtime.set_memory_limit(32 << 20);
        runtime.set_max_stack_size(512 << 10);
        let context = Context::full(&runtime).map_err(ApiError::internal)?;
        context.with(|ctx| -> rquickjs::Result<()> {
            let globals = ctx.globals();
            globals.set("uuid", Function::new(ctx.clone(), || Id::random().to_string())?)?;
            globals.set("utf8ByteLength", Function::new(ctx.clone(), |s: String| s.len() as u32)?)?;
            globals.set("options", serde_json::to_string(manifest).expect("serializable manifest"))?;
            let (module, ready) = Module::declare(ctx.clone(), "room", ROOM)?.eval()?;
            ready.finish::<()>()?;
            globals.set("createRoom", module.get::<_, Function>("createRoom")?)?;
            ctx.eval::<(), _>(r#"
                globalThis.crypto = { randomUUID: uuid };
                const room = createRoom(JSON.parse(options));
                globalThis.run = (person, input, streams) => {
                    try {
                        const watching = new Set(JSON.parse(streams));
                        const pushed = {};
                        const value = room(JSON.parse(person), JSON.parse(input), {
                            message(user, event) {
                                if (!watching.has(user)) return false;
                                (pushed.recipients ??= []).push(user);
                                pushed.message = event;
                                return true;
                            },
                            command(host) { pushed.host = host; },
                        });
                        return JSON.stringify({ value, ...pushed });
                    }
                    catch(e) {
                        const refusal = { status: e.status || 500, error: String(e.message) };
                        if (typeof e.code === "string") refusal.code = e.code;
                        return JSON.stringify(refusal);
                    }
                };
                globalThis.updateProfile = person => room.updateProfile(JSON.parse(person));
                globalThis.revoke = id => room.revoke(id);
                globalThis.expired = () => room.expired();
                globalThis.stored = (notice, route) =>
                    JSON.stringify(room.stored(JSON.parse(notice), JSON.parse(route)));
            "#)
        }).map_err(ApiError::internal)?;
        Ok(Self { context })
    }
    pub fn run(
        &self,
        person: &Value,
        input: &Value,
        subscribers: &[Id],
    ) -> Result<Value, ApiError> {
        let output = self
            .context
            .with(|ctx| -> rquickjs::Result<String> {
                ctx.globals().get::<_, Function>("run")?.call((
                    person.to_string(),
                    input.to_string(),
                    serde_json::to_string(subscribers).unwrap(),
                ))
            })
            .map_err(ApiError::internal)?;
        serde_json::from_str(&output).map_err(ApiError::internal)
    }
    pub fn update_profile(&self, person: &Value) -> Result<(), ApiError> {
        self.context
            .with(|ctx| {
                ctx.globals()
                    .get::<_, Function>("updateProfile")?
                    .call::<_, ()>((person.to_string(),))
            })
            .map_err(ApiError::internal)
    }
    pub fn revoke(&self, id: Id) {
        let _ = self.context.with(|ctx| -> rquickjs::Result<()> {
            ctx.globals()
                .get::<_, Function>("revoke")?
                .call((id.to_string(),))
        });
    }
    pub fn expired(&self) -> bool {
        self.context
            .with(|ctx| -> rquickjs::Result<bool> {
                ctx.globals().get::<_, Function>("expired")?.call(())
            })
            .unwrap_or(true)
    }
    /// Queues the notice of a changed record for those here who watch its
    /// scope (`room.stored`): `owner` is whose own scope it is, `skip` who
    /// made the change in this room. Answers whom to wake.
    pub fn stored(&self, notice: &Value, owner: Option<Id>, skip: Option<Id>) -> Vec<Id> {
        let route = serde_json::json!({ "owner": owner, "skip": skip });
        let woken = self
            .context
            .with(|ctx| -> rquickjs::Result<String> {
                ctx.globals()
                    .get::<_, Function>("stored")?
                    .call((notice.to_string(), route.to_string()))
            })
            .unwrap_or_default();
        serde_json::from_str::<Vec<String>>(&woken)
            .unwrap_or_default()
            .iter()
            .filter_map(|id| Id::parse(id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn trusted_room_runs_on_native_api_with_private_hosted_results() {
        let manifest = serde_json::from_value(json!({
            "protocol":1,"id":"cards","name":"Cards","description":"Table","version":"1.3.0",
            "authority":"host","seats":2
        }))
        .unwrap();
        let room = Authority::new(&manifest).unwrap();
        let call = |user: &str, frame: Id, mut input: Value| {
            input["frame"] = json!(frame);
            room.run(&json!({"id":user,"name":user}), &input, &[])
                .unwrap()
        };
        let alice = Id::random();
        let bob = Id::random();
        let carol = Id::random();
        let open = json!({"op":"open","initialState":{"points":0}});
        let opened = call("alice", alice, open.clone());
        assert_eq!(opened["value"]["host"], "alice", "{opened}");
        let epoch = &opened["value"]["epoch"];
        call("bob", bob, open.clone());
        let spectator = call("carol", carol, open);
        assert_eq!(spectator["value"]["seats"], json!(["alice", "bob"]));
        let command = json!({"op":"submit","kind":"play","data":"a","id":"once"});
        assert_eq!(call("carol", carol, command.clone())["status"], 403);
        assert_eq!(call("bob", bob, command.clone())["value"]["pending"], true);
        let decided = call(
            "alice",
            alice,
            json!({"op":"decide","id":"once","from":"bob","epoch":epoch,
            "expected":0,"patch":{"points":1},"assignments":{"bob":"private"},"result":"accepted"}),
        );
        assert_eq!(decided["value"]["revision"], 1, "{decided}");
        call(
            "alice",
            alice,
            json!({"op":"transfer","to":"bob","epoch":epoch}),
        );
        assert_eq!(
            call("bob", bob, command)["value"],
            json!({"revision":1,"result":"accepted"})
        );
        assert!(
            !call("carol", carol, json!({"op":"read","after":0}))
                .to_string()
                .contains("private")
        );
        assert_eq!(
            call("bob", bob, json!({"op":"read","after":0}))["value"]["assignment"],
            "private"
        );
    }

    #[test]
    fn notices_of_changed_records_reach_those_who_watch_but_the_writer() {
        let manifest = serde_json::from_value(json!({
            "protocol":1,"id":"notes","name":"Notes","description":"Pages","version":"1.0.0",
            "permissions":["storage.shared"]
        }))
        .unwrap();
        let room = Authority::new(&manifest).unwrap();
        let (alice, bob) = (Id::random(), Id::random());
        let call = |user: Id, input: Value| {
            let mut input = input;
            input["frame"] = json!(user);
            room.run(&json!({"id":user,"name":"x"}), &input, &[]).unwrap()
        };
        for user in [alice, bob] {
            let opened = call(user, json!({"op":"open","initialState":{}}));
            assert!(opened["value"]["sessionId"].is_string(), "{opened}");
            let watching = call(user, json!({"op":"watch","scopes":["instance","mine"]}));
            assert_eq!(watching["value"]["watching"], json!(["instance", "mine"]), "{watching}");
        }
        let page = |scope: &str| json!({"scope":scope,"key":"page/1","revision":4,"deleted":false,"author":alice,"updatedAt":1});
        assert_eq!(room.stored(&page("instance"), None, Some(alice)), [bob]);
        assert_eq!(room.stored(&page("mine"), Some(alice), None), [alice]);
        assert!(room.stored(&page("channel"), None, None).is_empty());
        let read = call(bob, json!({"op":"read","after":0}));
        assert_eq!(read["value"]["stored"][0]["key"], "page/1");
        assert_eq!(read["value"]["stored"].as_array().unwrap().len(), 1);
        let read = call(alice, json!({"op":"read","after":0}));
        assert_eq!(read["value"]["stored"][0]["scope"], "mine");
    }
}
