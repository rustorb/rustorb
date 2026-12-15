// rustorb classic C++ mapping: CORBA::Object operations, CORBA::ORB and
// policies.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_DETAIL_ORB_H
#define RUSTORB_CLASSIC_DETAIL_ORB_H

namespace CORBA {

inline Boolean Object::_is_a(const char* repository_id) {
  if (!handle_) {
    return std::strcmp(repository_id, _rorb_repository_id) == 0;
  }
  int32_t r = 0;
  rustorb::classic::Exc exc;
  rustorb::classic::check(
      rorb_object_is_a(handle_, repository_id, std::strlen(repository_id), &r, &exc), exc);
  return r != 0;
}

inline Boolean Object::_non_existent() {
  if (!handle_) return false;
  int32_t r = 0;
  rustorb::classic::Exc exc;
  rustorb::classic::check(rorb_object_non_existent(handle_, &r, &exc), exc);
  return r != 0;
}

template <typename T> T* Object::_get_interface() {
  if (!handle_) throw NO_IMPLEMENT(0, COMPLETED_NO);
  rorb_object* r = nullptr;
  rustorb::classic::Exc exc;
  rustorb::classic::check(rorb_object_get_interface(handle_, &r, &exc), exc);
  return T::_rorb_from_handle(r);
}

inline Boolean Object::_is_equivalent(Object_ptr other) {
  if (other == this) return true;
  if (!other || !handle_ || !other->handle_) return false;
  return rorb_object_is_equivalent(handle_, other->handle_) != 0;
}

inline ULong Object::_hash(ULong maximum) {
  if (!handle_) return static_cast<ULong>(reinterpret_cast<uintptr_t>(this) % (maximum ? maximum : 1));
  return rorb_object_hash(handle_, maximum);
}

// --- policies --------------------------------------------------------------------

typedef ULong PolicyType;

// A policy: its type and value as the C ABI carries them (POA policies,
// BiDirPolicy).
class Policy : public virtual Object {
 public:
  Policy(PolicyType type, uint64_t value) : type_(type), value_(value) {}
  static Policy_ptr _duplicate(Policy_ptr p) {
    if (p) p->_rorb_ref();
    return p;
  }
  static Policy_ptr _narrow(Object_ptr o) { return _duplicate(dynamic_cast<Policy_ptr>(o)); }
  static Policy_ptr _nil() { return nullptr; }
  PolicyType policy_type() const { return type_; }
  Policy_ptr copy() const { return new Policy(type_, value_); }
  void destroy() {}
  uint64_t _rorb_value() const { return value_; }

 private:
  PolicyType type_;
  uint64_t value_;
};
typedef ObjVar<Policy> Policy_var;
typedef ObjOut<Policy> Policy_out;
typedef Sequence<Policy_var> PolicyList;
typedef SeqVar<PolicyList> PolicyList_var;

typedef short PolicyErrorCode;
class PolicyError : public UserException {
 public:
  PolicyError() : reason(0) {}
  explicit PolicyError(PolicyErrorCode r) : reason(r) {}
  void _raise() const override { throw *this; }
  const char* _name() const override { return "PolicyError"; }
  const char* _rep_id() const override { return "IDL:omg.org/CORBA/PolicyError:1.0"; }
  PolicyErrorCode reason;
};

// --- ORB ---------------------------------------------------------------------------

class Environment;
typedef Environment* Environment_ptr;

class ORB : public virtual Object {
 public:
  class InvalidName : public UserException {
   public:
    void _raise() const override { throw *this; }
    const char* _name() const override { return "InvalidName"; }
    const char* _rep_id() const override { return "IDL:omg.org/CORBA/ORB/InvalidName:1.0"; }
  };
  typedef char* ObjectId;
  typedef String_var ObjectId_var;

  // Takes orb.
  explicit ORB(rorb_orb* orb) : orb_(orb) {}
  ~ORB() override { rorb_orb_release(orb_); }

  static ORB_ptr _duplicate(ORB_ptr o) {
    if (o) o->_rorb_ref();
    return o;
  }
  static ORB_ptr _nil() { return nullptr; }
  static ORB_ptr _narrow(Object_ptr o) { return _duplicate(dynamic_cast<ORB_ptr>(o)); }

  char* object_to_string(Object_ptr obj) {
    if (obj && !obj->_rorb_handle()) throw MARSHAL(4, COMPLETED_NO);
    rorb_bytes b{};
    rustorb::classic::Exc exc;
    rustorb::classic::check(
        rorb_orb_object_to_string(orb_, obj ? obj->_rorb_handle() : nullptr, &b, &exc), exc);
    char* r = string_alloc(static_cast<ULong>(b.len));
    std::memcpy(r, b.data, b.len);
    r[b.len] = 0;
    rorb_bytes_free(b);
    return r;
  }
  Object_ptr string_to_object(const char* s) {
    rorb_object* h = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_orb_string_to_object(orb_, s, std::strlen(s), &h, &exc), exc);
    return h ? new Object(h) : nullptr;
  }

  // RootPOA, POACurrent and omniINSPOA are local objects of the classic
  // runtime (PortableServer.h); the rest come from the core.
  Object_ptr resolve_initial_references(const char* name);

  // resolve_initial_references("omniINSPOA") (PortableServer.h).
  Object_ptr _rorb_ins_poa();
  void run() { rorb_orb_run(orb_); }
  Boolean work_pending() {
    int32_t r = 0;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_orb_work_pending(orb_, &r, &exc), exc);
    return r != 0;
  }
  void perform_work() {
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_orb_perform_work(orb_, &exc), exc);
  }
  void shutdown(Boolean wait_for_completion) {
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_orb_shutdown(orb_, wait_for_completion ? 1 : 0, &exc), exc);
  }
  void destroy();

  Policy_ptr create_policy(PolicyType type, const Any& value) {
    uint64_t raw = 0;
    rustorb::classic::Exc exc;
    rorb_status st = rorb_orb_create_policy(orb_, type, value._rorb_any(), &raw, &exc);
    if (st == RORB_LOCAL_EXCEPTION && exc.local == RORB_POLICY_ERROR) {
      throw PolicyError(static_cast<PolicyErrorCode>(exc.index));
    }
    rustorb::classic::check(st, exc);
    return new Policy(type, raw);
  }

  void register_initial_reference(const char* name, Object_ptr obj) {
    if (!obj) throw BAD_PARAM(27, COMPLETED_NO);
    rustorb::classic::Exc exc;
    rorb_status st;
    if (obj->_rorb_handle()) {
      st = rorb_orb_register_initial_reference(orb_, name, std::strlen(name),
                                               obj->_rorb_handle(), &exc);
    } else {
      Object::_duplicate(obj);
      st = rorb_orb_register_local_initial_reference(
          orb_, name, std::strlen(name), obj,
          [](void* o) { CORBA::release(static_cast<Object_ptr>(o)); }, &exc);
    }
    if (st == RORB_LOCAL_EXCEPTION && exc.local == RORB_INVALID_NAME) throw InvalidName();
    rustorb::classic::check(st, exc);
  }

  // The DII (detail/dii.h).
  typedef Sequence<ObjVar<Request>> RequestSeq;
  void create_list(Long count, ObjOut<NVList> new_list);
  // The parameters of an Interface Repository operation (a
  // CORBA::OperationDef of the stubs generated from
  // InterfaceRepository.idl): one item per parameter with its name, mode
  // and an any of its type without a value.
  template <typename T = OperationDef>
  void create_operation_list(typename std::common_type<T>::type* oper,
                             ObjOut<NVList> new_list);
  void create_named_value(ObjOut<NamedValue> nv);
  void create_exception_list(ObjOut<ExceptionList> list);
  void create_environment(ObjOut<Environment> env);
  void create_context_list(ObjOut<ContextList> list);
  void get_default_context(ObjOut<Context> ctx);
  void send_multiple_requests_oneway(const RequestSeq& req);
  void send_multiple_requests_deferred(const RequestSeq& req);
  Boolean poll_next_response();
  void get_next_response(ObjOut<Request> req);

  rorb_orb* _rorb_orb() const { return orb_; }

 private:
  rorb_orb* orb_;
};
typedef ObjVar<ORB> ORB_var;
typedef ObjOut<ORB> ORB_out;

}  // namespace CORBA

namespace rustorb {
namespace classic {

// The ORB of the process: ORB_init returns the same one until it is
// destroyed.
struct OrbState {
  std::mutex mutex;
  CORBA::ORB_ptr orb = nullptr;
};
inline OrbState& orb_state() {
  static OrbState s;
  return s;
}

}  // namespace classic
}  // namespace rustorb

namespace CORBA {

inline ORB_ptr ORB_init(int& argc, char** argv, const char* orb_identifier = "") {
  (void)orb_identifier;
  auto& st = rustorb::classic::orb_state();
  std::lock_guard<std::mutex> lock(st.mutex);
  if (st.orb) return ORB::_duplicate(st.orb);
  rorb_orb* h = nullptr;
  rustorb::classic::Exc exc;
  rustorb::classic::check(rorb_orb_init(&argc, argv, &h, &exc), exc);
  st.orb = new ORB(h);
  return ORB::_duplicate(st.orb);
}

inline void ORB::destroy() {
  rustorb::classic::Exc exc;
  rorb_status s = rorb_orb_destroy(orb_, &exc);
  auto& st = rustorb::classic::orb_state();
  {
    std::lock_guard<std::mutex> lock(st.mutex);
    if (st.orb == this) {
      st.orb = nullptr;
      CORBA::release(this);
    }
  }
  rustorb::classic::check(s, exc);
}

}  // namespace CORBA

namespace BiDirPolicy {

typedef CORBA::UShort BidirectionalPolicyValue;
const BidirectionalPolicyValue NORMAL = 0;
const BidirectionalPolicyValue BOTH = 1;
const CORBA::PolicyType BIDIRECTIONAL_POLICY_TYPE = 37;

class BidirectionalPolicy;
typedef BidirectionalPolicy* BidirectionalPolicy_ptr;
class BidirectionalPolicy : public CORBA::Policy {
 public:
  explicit BidirectionalPolicy(BidirectionalPolicyValue v)
      : CORBA::Policy(BIDIRECTIONAL_POLICY_TYPE, v) {}
  BidirectionalPolicyValue value() const {
    return static_cast<BidirectionalPolicyValue>(_rorb_value());
  }
  static BidirectionalPolicy_ptr _narrow(CORBA::Object_ptr o) {
    auto* p = dynamic_cast<BidirectionalPolicy_ptr>(o);
    if (p) p->_rorb_ref();
    return p;
  }
};
typedef CORBA::ObjVar<BidirectionalPolicy> BidirectionalPolicy_var;

}  // namespace BiDirPolicy

#endif  // RUSTORB_CLASSIC_DETAIL_ORB_H
