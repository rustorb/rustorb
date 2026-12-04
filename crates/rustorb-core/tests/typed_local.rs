//! Calls to a servant of the same ORB with the generated Rust types, no CDR
//! (`ObjectRef::call_typed`, docs/typed-local-calls.md): a servant that
//! takes the call record runs it on the calling thread; anything else is
//! left to the usual path (`Ok(false)`).

use std::any::Any;
use std::sync::{Arc, Mutex, MutexGuard};

use rustorb_core::cdr::CdrEncode;
use rustorb_core::stats::{self, Counter};
use rustorb_core::{
    CompletionStatus, EndpointAddr, IdAssignment, InStream, Lifespan, ObjectRef, Orb, OrbOptions,
    Poa, PoaCurrent, Policy, Servant, ServerReply, SystemException, SystemExceptionKind,
    ThreadPolicy,
};

const ID: &str = "IDL:test/Adder:1.0";

/// The counters are per process: one test at a time.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    stats::set_enabled(true);
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The record a generated stub would make for `long add(in long a, in
/// sequence<long> b)`: the in arguments as pointers, the result to fill.
struct AddCall {
    a: i32,
    b: *const [i32],
    ret: Option<Result<i32, SystemException>>,
}

/// A record of an operation the servant does not have.
struct OtherCall;

struct Adder {
    /// The object id `PoaCurrent` gave during the last call.
    seen: Mutex<Option<Vec<u8>>>,
    poa: Mutex<Option<Poa>>,
}

impl Adder {
    fn add(&self, a: i32, b: &[i32]) -> Result<i32, SystemException> {
        if a < 0 {
            return Err(SystemException::new(
                SystemExceptionKind::BAD_PARAM,
                7,
                CompletionStatus::No,
            ));
        }
        if a == 999 {
            panic!("servant failed");
        }
        if self.poa.lock().unwrap().is_some() {
            *self.seen.lock().unwrap() = PoaCurrent::get_object_id().ok();
        }
        Ok(a + b.iter().sum::<i32>())
    }
}

impl Servant for Adder {
    fn repository_id(&self) -> &str {
        ID
    }

    fn dispatch(
        &self,
        operation: &str,
        input: &mut InStream<'_>,
        reply: &mut ServerReply,
    ) -> Result<(), SystemException> {
        match operation {
            "add" => {
                let a = input.read::<i32>()?;
                let b = input.read::<Vec<i32>>()?;
                let r = self.add(a, &b)?;
                reply.output().write_i32(r);
                Ok(())
            }
            _ => Err(SystemException::new(
                SystemExceptionKind::BAD_OPERATION,
                0,
                CompletionStatus::No,
            )),
        }
    }

    fn call_typed(&self, operation: &str, call: &mut dyn Any) -> Result<bool, SystemException> {
        match operation {
            "add" => {
                let Some(call) = call.downcast_mut::<AddCall>() else {
                    return Ok(false);
                };
                // SAFETY: the caller's slice, alive for the call.
                let b = unsafe { &*call.b };
                call.ret = Some(self.add(call.a, b));
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn setup(policies: &[Policy]) -> (Orb, Arc<Adder>, ObjectRef, Poa) {
    let orb = Orb::with_options(OrbOptions {
        endpoints: vec![EndpointAddr {
            host: "127.0.0.1".into(),
            port: 0,
        }],
        ..OrbOptions::default()
    })
    .unwrap();
    let root = orb.root_poa().unwrap();
    let mut all = vec![
        Policy::Lifespan(Lifespan::Persistent),
        Policy::IdAssignment(IdAssignment::User),
    ];
    all.extend_from_slice(policies);
    let poa = root
        .create_poa("typed", Some(&root.the_poa_manager()), &all)
        .unwrap();
    let adder = Arc::new(Adder {
        seen: Mutex::new(None),
        poa: Mutex::new(None),
    });
    poa.activate_object_with_id(b"adder", adder.clone())
        .unwrap();
    root.the_poa_manager().activate().unwrap();
    let obj = poa.id_to_reference(b"adder").unwrap();
    (orb, adder, obj, poa)
}

/// `add` the way a generated stub does: the typed call, else the request.
fn add(obj: &ObjectRef, a: i32, b: &[i32]) -> (Result<i32, SystemException>, bool) {
    let mut call = AddCall {
        a,
        b: b as *const [i32],
        ret: None,
    };
    match obj.call_typed("add", &mut call) {
        Ok(true) => (call.ret.take().unwrap(), true),
        Err(e) => (Err(e), true),
        Ok(false) => {
            let r = obj
                .request("add")
                .args(|out| {
                    out.write_i32(a);
                    b.to_vec().encode(out)?;
                    Ok(())
                })
                .invoke()
                .and_then(|reply| Ok(reply.input().read::<i32>()?))
                .map_err(|e| match e {
                    rustorb_core::Exception::System(e) => e,
                    rustorb_core::Exception::User(_) => panic!("user exception"),
                });
            (r, false)
        }
    }
}

fn typed_calls<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let before = stats::snapshot();
    let out = f();
    (
        out,
        stats::snapshot().since(&before).get(Counter::local_typed),
    )
}

#[test]
fn a_servant_that_takes_the_record_runs_it() {
    let _serial = serial();
    let (orb, adder, obj, poa) = setup(&[]);
    *adder.poa.lock().unwrap() = Some(poa);
    let ((r, typed), n) = typed_calls(|| add(&obj, 1, &[2, 3, 4]));
    assert_eq!(r.unwrap(), 10);
    assert!(typed);
    assert_eq!(n, 1);
    // PoaCurrent knows the object during the call.
    assert_eq!(adder.seen.lock().unwrap().as_deref(), Some(&b"adder"[..]));
    *adder.poa.lock().unwrap() = None;
    orb.destroy().unwrap();
}

#[test]
fn exceptions_and_panics_come_back() {
    let _serial = serial();
    let (orb, _adder, obj, _poa) = setup(&[]);
    let (r, typed) = add(&obj, -1, &[]);
    let e = r.unwrap_err();
    assert!(typed);
    assert!(e.is(SystemExceptionKind::BAD_PARAM));
    assert_eq!(e.minor, 7);
    let (r, _) = add(&obj, 999, &[]);
    let e = r.unwrap_err();
    assert!(e.is(SystemExceptionKind::UNKNOWN));
    assert_eq!(e.completed, CompletionStatus::Maybe);
    orb.destroy().unwrap();
}

#[test]
fn records_the_servant_does_not_know_go_the_usual_way() {
    let _serial = serial();
    let (orb, _adder, obj, _poa) = setup(&[]);
    let (done, n) = typed_calls(|| obj.call_typed("add", &mut OtherCall).unwrap());
    assert!(!done);
    assert_eq!(n, 0);
    let (done, _) = typed_calls(|| obj.call_typed("sub", &mut OtherCall).unwrap());
    assert!(!done);
    orb.destroy().unwrap();
}

#[test]
fn other_threads_and_a_holding_manager_go_the_usual_way() {
    let _serial = serial();
    let (orb, _adder, obj, _poa) = setup(&[Policy::Thread(ThreadPolicy::SingleThread)]);
    let ((r, typed), n) = typed_calls(|| add(&obj, 1, &[1]));
    assert_eq!(r.unwrap(), 2);
    assert!(!typed);
    assert_eq!(n, 0);
    orb.destroy().unwrap();

    let (orb, _adder, obj, poa) = setup(&[]);
    poa.the_poa_manager().hold_requests(false).unwrap();
    let mut call = AddCall {
        a: 1,
        b: &[][..] as *const [i32],
        ret: None,
    };
    assert!(!obj.call_typed("add", &mut call).unwrap());
    poa.the_poa_manager().activate().unwrap();
    assert!(obj.call_typed("add", &mut call).unwrap());
    orb.destroy().unwrap();
}

#[test]
fn a_deactivated_object_goes_the_usual_way() {
    let _serial = serial();
    let (orb, _adder, obj, poa) = setup(&[]);
    poa.deactivate_object(b"adder").unwrap();
    let mut call = AddCall {
        a: 1,
        b: &[][..] as *const [i32],
        ret: None,
    };
    assert!(!obj.call_typed("add", &mut call).unwrap());
    // The usual path finds nothing either.
    let (r, typed) = add(&obj, 1, &[]);
    assert!(!typed);
    assert!(r.unwrap_err().is(SystemExceptionKind::OBJECT_NOT_EXIST));
    orb.destroy().unwrap();
}

/// The reference keeps the POA and ObjectId it found between calls: a
/// call after the object was deactivated and activated again, or after its
/// POA was destroyed and created again, still finds the servant of now.
#[test]
fn the_kept_target_follows_the_object() {
    let _serial = serial();
    let (orb, _adder, obj, poa) = setup(&[]);
    assert_eq!(add(&obj, 1, &[2]), (Ok(3), true));
    poa.deactivate_object(b"adder").unwrap();
    let (r, typed) = add(&obj, 1, &[]);
    assert!(!typed);
    assert!(r.unwrap_err().is(SystemExceptionKind::OBJECT_NOT_EXIST));
    let again = Arc::new(Adder {
        seen: Mutex::new(None),
        poa: Mutex::new(None),
    });
    poa.activate_object_with_id(b"adder", again).unwrap();
    assert_eq!(add(&obj, 1, &[2]), (Ok(3), true));

    // The same POA name and policies (PERSISTENT, USER_ID): the same key.
    let root = orb.root_poa().unwrap();
    poa.destroy(false, true).unwrap();
    let poa = root
        .create_poa(
            "typed",
            Some(&root.the_poa_manager()),
            &[
                Policy::Lifespan(Lifespan::Persistent),
                Policy::IdAssignment(IdAssignment::User),
            ],
        )
        .unwrap();
    let third = Arc::new(Adder {
        seen: Mutex::new(None),
        poa: Mutex::new(Some(poa.clone())),
    });
    poa.activate_object_with_id(b"adder", third.clone())
        .unwrap();
    let ((r, typed), n) = typed_calls(|| add(&obj, 4, &[5]));
    assert_eq!(r.unwrap(), 9);
    // The first call after the POA came back may take the usual path (it
    // drops the old target); the next is typed again, on the new servant.
    let ((r, typed2), _) = typed_calls(|| add(&obj, 4, &[5]));
    assert_eq!(r.unwrap(), 9);
    assert!(typed2, "typed {typed} n {n}");
    assert_eq!(third.seen.lock().unwrap().as_deref(), Some(&b"adder"[..]));
    *third.poa.lock().unwrap() = None;
    orb.destroy().unwrap();
}

#[test]
fn a_reference_to_another_process_goes_the_usual_way() {
    let _serial = serial();
    let (server, _adder, obj, _poa) = setup(&[]);
    let client = Orb::with_options(OrbOptions::default()).unwrap();
    let remote = client
        .string_to_object(&server.object_to_string(Some(&obj)).unwrap())
        .unwrap()
        .unwrap();
    let ((r, typed), n) = typed_calls(|| add(&remote, 2, &[3]));
    assert_eq!(r.unwrap(), 5);
    assert!(!typed);
    assert_eq!(n, 0);
    client.destroy().unwrap();
    server.destroy().unwrap();
}
