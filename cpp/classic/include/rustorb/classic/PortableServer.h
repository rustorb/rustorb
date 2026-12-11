// rustorb classic C++ mapping: PortableServer (POA, POAManager,
// servants). Included by <rustorb/classic/CORBA.h>.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_PORTABLESERVER_H
#define RUSTORB_CLASSIC_PORTABLESERVER_H

#include <rustorb/classic/CORBA.h>

namespace PortableServer {

class POA;
typedef POA* POA_ptr;
typedef CORBA::ObjVar<POA> POA_var;
class POAManager;
typedef POAManager* POAManager_ptr;
typedef CORBA::ObjVar<POAManager> POAManager_var;

typedef CORBA::OctetSeq ObjectId;
typedef CORBA::SeqVar<ObjectId> ObjectId_var;
typedef CORBA::SeqOut<ObjectId> ObjectId_out;

inline ObjectId* string_to_ObjectId(const char* s) {
  size_t n = std::strlen(s);
  const CORBA::ULong len = static_cast<CORBA::ULong>(n);
  CORBA::Octet* buf = ObjectId::allocbuf(len);
  if (n) std::memcpy(buf, s, n);
  return new ObjectId(len, len, buf, true);
}
inline char* ObjectId_to_string(const ObjectId& id) {
  for (CORBA::ULong i = 0; i < id.length(); ++i) {
    if (id[i] == 0) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  }
  char* s = CORBA::string_alloc(id.length());
  if (id.length()) std::memcpy(s, id.get_buffer(), id.length());
  s[id.length()] = 0;
  return s;
}

// --- servants ------------------------------------------------------------------------

// The base of servants. Servants are reference counted (as in mapping 1.1
// and later, where RefCountServantBase is only kept for old code): made
// with new at count 1, deleted by the last _remove_ref. The POA holds a
// reference while the servant is active.
class ServantBase {
 public:
  virtual ~ServantBase() = default;

  virtual POA_ptr _default_POA();
  virtual CORBA::Boolean _is_a(const char* repository_id);
  virtual CORBA::Boolean _non_existent() { return false; }

  virtual void _add_ref() { count_.fetch_add(1, std::memory_order_relaxed); }
  virtual void _remove_ref() {
    if (count_.fetch_sub(1, std::memory_order_acq_rel) == 1) delete this;
  }
  CORBA::ULong _refcount_value() const { return count_.load(std::memory_order_relaxed); }

  // Implemented by the skeletons.
  virtual const char* _rorb_repository_id() const = 0;
  virtual rorb_status _rorb_dispatch(const char* op, size_t len, rorb_in* in,
                                     rorb_server_reply* reply) = 0;
  virtual CORBA::Boolean _rorb_is_a(const char* id) const = 0;
  // The core's side of this servant (a new handle the caller releases).
  rorb_servant* _rorb_servant();

 protected:
  ServantBase() : count_(1) {}
  ServantBase(const ServantBase&) : count_(1) {}
  ServantBase& operator=(const ServantBase&) { return *this; }

  // _this() of the skeletons: the object of the running request for this
  // servant, or a reference from _default_POA() (activating it
  // implicitly). A new core handle.
  rorb_object* _rorb_this();

 private:
  std::atomic<CORBA::ULong> count_;
};
typedef ServantBase* Servant;

// Kept for code written for mapping 1.0, where only it counted references.
class RefCountServantBase : public virtual ServantBase {
 protected:
  RefCountServantBase() = default;
};

class ServantBase_var {
 public:
  ServantBase_var() : p_(nullptr) {}
  ServantBase_var(ServantBase* p) : p_(p) {}
  ServantBase_var(const ServantBase_var& o) : p_(o.p_) {
    if (p_) p_->_add_ref();
  }
  ~ServantBase_var() {
    if (p_) p_->_remove_ref();
  }
  ServantBase_var& operator=(ServantBase* p) {
    if (p_) p_->_remove_ref();
    p_ = p;
    return *this;
  }
  ServantBase_var& operator=(const ServantBase_var& o) {
    if (this != &o) {
      if (o.p_) o.p_->_add_ref();
      if (p_) p_->_remove_ref();
      p_ = o.p_;
    }
    return *this;
  }
  ServantBase* operator->() const { return p_; }
  ServantBase* in() const { return p_; }
  ServantBase* _retn() {
    ServantBase* r = p_;
    p_ = nullptr;
    return r;
  }

 private:
  ServantBase* p_;
};

// Servant_var<T> (mapping 1.3, 1.36.3): owns one reference of a reference
// counted servant. Converts to T* like the other ORBs' Servant_var, so that it
// can be passed to activate_object and the like.
template <typename T> class Servant_var {
 public:
  Servant_var() : p_(nullptr) {}
  Servant_var(T* p) : p_(p) {}
  Servant_var(const Servant_var& o) : p_(o.p_) {
    if (p_) p_->_add_ref();
  }
  ~Servant_var() {
    if (p_) p_->_remove_ref();
  }
  Servant_var& operator=(T* p) {
    if (p_ != p) {
      if (p_) p_->_remove_ref();
      p_ = p;
    }
    return *this;
  }
  Servant_var& operator=(const Servant_var& o) {
    if (this != &o) {
      if (o.p_) o.p_->_add_ref();
      if (p_) p_->_remove_ref();
      p_ = o.p_;
    }
    return *this;
  }
  T* operator->() const { return p_; }
  T& operator*() const { return *p_; }
  operator T*() const { return p_; }
  T* in() const { return p_; }
  T*& inout() { return p_; }
  T*& out() {
    if (p_) p_->_remove_ref();
    p_ = nullptr;
    return p_;
  }
  T* _retn() {
    T* r = p_;
    p_ = nullptr;
    return r;
  }

 private:
  T* p_;
};

// --- policies -------------------------------------------------------------------------

enum ThreadPolicyValue { ORB_CTRL_MODEL, SINGLE_THREAD_MODEL, MAIN_THREAD_MODEL };
enum LifespanPolicyValue { TRANSIENT, PERSISTENT };
enum IdUniquenessPolicyValue { UNIQUE_ID, MULTIPLE_ID };
enum IdAssignmentPolicyValue { USER_ID, SYSTEM_ID };
enum ImplicitActivationPolicyValue { IMPLICIT_ACTIVATION, NO_IMPLICIT_ACTIVATION };
enum ServantRetentionPolicyValue { RETAIN, NON_RETAIN };
enum RequestProcessingPolicyValue {
  USE_ACTIVE_OBJECT_MAP_ONLY,
  USE_DEFAULT_SERVANT,
  USE_SERVANT_MANAGER
};

const CORBA::PolicyType THREAD_POLICY_ID = RORB_THREAD_POLICY_ID;
const CORBA::PolicyType LIFESPAN_POLICY_ID = RORB_LIFESPAN_POLICY_ID;
const CORBA::PolicyType ID_UNIQUENESS_POLICY_ID = RORB_ID_UNIQUENESS_POLICY_ID;
const CORBA::PolicyType ID_ASSIGNMENT_POLICY_ID = RORB_ID_ASSIGNMENT_POLICY_ID;
const CORBA::PolicyType IMPLICIT_ACTIVATION_POLICY_ID = RORB_IMPLICIT_ACTIVATION_POLICY_ID;
const CORBA::PolicyType SERVANT_RETENTION_POLICY_ID = RORB_SERVANT_RETENTION_POLICY_ID;
const CORBA::PolicyType REQUEST_PROCESSING_POLICY_ID = RORB_REQUEST_PROCESSING_POLICY_ID;

#define RUSTORB_CLASSIC_POA_POLICY(NAME, VALUE, ID)                                      \
  class NAME;                                                                           \
  typedef NAME* NAME##_ptr;                                                             \
  class NAME : public CORBA::Policy {                                                   \
   public:                                                                              \
    explicit NAME(VALUE v) : CORBA::Policy(ID, static_cast<uint64_t>(v)) {}             \
    VALUE value() const { return static_cast<VALUE>(_rorb_value()); }                   \
    static NAME##_ptr _narrow(CORBA::Object_ptr o) {                                    \
      auto* p = dynamic_cast<NAME##_ptr>(o);                                            \
      if (p) p->_rorb_ref();                                                            \
      return p;                                                                         \
    }                                                                                   \
  };                                                                                    \
  typedef CORBA::ObjVar<NAME> NAME##_var;

RUSTORB_CLASSIC_POA_POLICY(ThreadPolicy, ThreadPolicyValue, THREAD_POLICY_ID)
RUSTORB_CLASSIC_POA_POLICY(LifespanPolicy, LifespanPolicyValue, LIFESPAN_POLICY_ID)
RUSTORB_CLASSIC_POA_POLICY(IdUniquenessPolicy, IdUniquenessPolicyValue, ID_UNIQUENESS_POLICY_ID)
RUSTORB_CLASSIC_POA_POLICY(IdAssignmentPolicy, IdAssignmentPolicyValue, ID_ASSIGNMENT_POLICY_ID)
RUSTORB_CLASSIC_POA_POLICY(ImplicitActivationPolicy, ImplicitActivationPolicyValue,
                           IMPLICIT_ACTIVATION_POLICY_ID)
RUSTORB_CLASSIC_POA_POLICY(ServantRetentionPolicy, ServantRetentionPolicyValue,
                           SERVANT_RETENTION_POLICY_ID)
RUSTORB_CLASSIC_POA_POLICY(RequestProcessingPolicy, RequestProcessingPolicyValue,
                           REQUEST_PROCESSING_POLICY_ID)
#undef RUSTORB_CLASSIC_POA_POLICY

// --- POAManager -----------------------------------------------------------------------

#define RUSTORB_CLASSIC_LOCAL_EXCEPTION(NAME, ID)                     \
  class NAME : public CORBA::UserException {                         \
   public:                                                           \
    void _raise() const override { throw *this; }                    \
    const char* _name() const override { return #NAME; }             \
    const char* _rep_id() const override { return ID; }              \
  };

class POAManager : public virtual CORBA::Object {
 public:
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(AdapterInactive,
                                  "IDL:omg.org/PortableServer/POAManager/AdapterInactive:1.0")
  enum State { HOLDING, ACTIVE, DISCARDING, INACTIVE };

  // Takes m.
  explicit POAManager(rorb_poa_manager* m) : m_(m) {}
  ~POAManager() override { rorb_poa_manager_release(m_); }
  static POAManager_ptr _duplicate(POAManager_ptr p) {
    if (p) p->_rorb_ref();
    return p;
  }
  static POAManager_ptr _narrow(CORBA::Object_ptr o) {
    return _duplicate(dynamic_cast<POAManager_ptr>(o));
  }
  static POAManager_ptr _nil() { return nullptr; }

  void activate() { call(rorb_poa_manager_activate(m_, &exc_)); }
  void hold_requests(CORBA::Boolean wait) {
    call(rorb_poa_manager_hold_requests(m_, wait ? 1 : 0, &exc_));
  }
  void discard_requests(CORBA::Boolean wait) {
    call(rorb_poa_manager_discard_requests(m_, wait ? 1 : 0, &exc_));
  }
  void deactivate(CORBA::Boolean etherealize, CORBA::Boolean wait) {
    call(rorb_poa_manager_deactivate(m_, etherealize ? 1 : 0, wait ? 1 : 0, &exc_));
  }
  State get_state() { return static_cast<State>(rorb_poa_manager_get_state(m_)); }
  char* get_id() {
    size_t len = 0;
    const char* s = rorb_poa_manager_get_id(m_, &len);
    char* r = CORBA::string_alloc(static_cast<CORBA::ULong>(len));
    std::memcpy(r, s, len);
    r[len] = 0;
    return r;
  }

  rorb_poa_manager* _rorb_manager() const { return m_; }

 private:
  void call(rorb_status st) {
    rustorb::classic::Exc exc;
    std::swap(static_cast<rorb_exception&>(exc), exc_);
    rustorb::classic::check(st, exc);
  }
  rorb_poa_manager* m_;
  rorb_exception exc_{};
};

// --- POA ----------------------------------------------------------------------------

class POA : public virtual CORBA::Object {
 public:
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(AdapterAlreadyExists,
                                  "IDL:omg.org/PortableServer/POA/AdapterAlreadyExists:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(AdapterNonExistent,
                                  "IDL:omg.org/PortableServer/POA/AdapterNonExistent:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(NoServant, "IDL:omg.org/PortableServer/POA/NoServant:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(ObjectAlreadyActive,
                                  "IDL:omg.org/PortableServer/POA/ObjectAlreadyActive:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(ObjectNotActive,
                                  "IDL:omg.org/PortableServer/POA/ObjectNotActive:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(ServantAlreadyActive,
                                  "IDL:omg.org/PortableServer/POA/ServantAlreadyActive:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(ServantNotActive,
                                  "IDL:omg.org/PortableServer/POA/ServantNotActive:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(WrongAdapter, "IDL:omg.org/PortableServer/POA/WrongAdapter:1.0")
  RUSTORB_CLASSIC_LOCAL_EXCEPTION(WrongPolicy, "IDL:omg.org/PortableServer/POA/WrongPolicy:1.0")
  class InvalidPolicy : public CORBA::UserException {
   public:
    InvalidPolicy() : index(0) {}
    explicit InvalidPolicy(CORBA::UShort i) : index(i) {}
    void _raise() const override { throw *this; }
    const char* _name() const override { return "InvalidPolicy"; }
    const char* _rep_id() const override {
      return "IDL:omg.org/PortableServer/POA/InvalidPolicy:1.0";
    }
    CORBA::UShort index;
  };

  // Takes p.
  explicit POA(rorb_poa* p) : p_(p) {}
  ~POA() override { rorb_poa_release(p_); }
  static POA_ptr _duplicate(POA_ptr p) {
    if (p) p->_rorb_ref();
    return p;
  }
  static POA_ptr _narrow(CORBA::Object_ptr o) { return _duplicate(dynamic_cast<POA_ptr>(o)); }
  static POA_ptr _nil() { return nullptr; }

  char* the_name() {
    size_t len = 0;
    const char* s = rorb_poa_name(p_, &len);
    char* r = CORBA::string_alloc(static_cast<CORBA::ULong>(len));
    std::memcpy(r, s, len);
    r[len] = 0;
    return r;
  }
  POA_ptr the_parent() {
    rorb_poa* q = rorb_poa_parent(p_);
    return q ? new POA(q) : nullptr;
  }
  POAManager_ptr the_POAManager() { return new POAManager(rorb_poa_the_manager(p_)); }

  POA_ptr create_POA(const char* name, POAManager_ptr manager, const CORBA::PolicyList& policies) {
    std::vector<rorb_policy> ps;
    for (CORBA::ULong i = 0; i < policies.length(); ++i) {
      CORBA::Policy_ptr q = policies[i].in();
      if (!q) throw InvalidPolicy(static_cast<CORBA::UShort>(i));
      ps.push_back(rorb_policy{q->policy_type(), static_cast<uint32_t>(q->_rorb_value())});
    }
    rorb_poa* child = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(
        rorb_poa_create_poa(p_, name, std::strlen(name),
                            manager ? manager->_rorb_manager() : nullptr, ps.data(), ps.size(),
                            &child, &exc),
        exc);
    return new POA(child);
  }
  POA_ptr find_POA(const char* name, CORBA::Boolean activate_it) {
    rorb_poa* child = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(
        rorb_poa_find_poa(p_, name, std::strlen(name), activate_it ? 1 : 0, &child, &exc), exc);
    return new POA(child);
  }
  void destroy(CORBA::Boolean etherealize_objects, CORBA::Boolean wait_for_completion) {
    rustorb::classic::Exc exc;
    rustorb::classic::check(
        rorb_poa_destroy(p_, etherealize_objects ? 1 : 0, wait_for_completion ? 1 : 0, &exc),
        exc);
  }

#define RUSTORB_CLASSIC_CREATE_POLICY(NAME, TYPE)                    \
  TYPE##_ptr create_##NAME(TYPE##Value v) { return new TYPE(v); }
  RUSTORB_CLASSIC_CREATE_POLICY(thread_policy, ThreadPolicy)
  RUSTORB_CLASSIC_CREATE_POLICY(lifespan_policy, LifespanPolicy)
  RUSTORB_CLASSIC_CREATE_POLICY(id_uniqueness_policy, IdUniquenessPolicy)
  RUSTORB_CLASSIC_CREATE_POLICY(id_assignment_policy, IdAssignmentPolicy)
  RUSTORB_CLASSIC_CREATE_POLICY(implicit_activation_policy, ImplicitActivationPolicy)
  RUSTORB_CLASSIC_CREATE_POLICY(servant_retention_policy, ServantRetentionPolicy)
  RUSTORB_CLASSIC_CREATE_POLICY(request_processing_policy, RequestProcessingPolicy)
#undef RUSTORB_CLASSIC_CREATE_POLICY

  ObjectId* activate_object(Servant servant) {
    rorb_bytes id{};
    rustorb::classic::Exc exc;
    Handle s(servant);
    rustorb::classic::check(rorb_poa_activate_object(p_, s.h, &id, &exc), exc);
    return take_id(id);
  }
  void activate_object_with_id(const ObjectId& id, Servant servant) {
    rustorb::classic::Exc exc;
    Handle s(servant);
    rustorb::classic::check(
        rorb_poa_activate_object_with_id(p_, id.get_buffer(), id.length(), s.h, &exc), exc);
    if (ins_orb_) rorb_object_release(ins_key(id));
  }
  void deactivate_object(const ObjectId& id) {
    if (ins_orb_) {
      // A key that is not registered is not an error here.
      rustorb::classic::Exc ignored;
      rorb_orb_unregister_object_key(ins_orb_, reinterpret_cast<const char*>(id.get_buffer()),
                                     id.length(), &ignored);
    }
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_deactivate_object(p_, id.get_buffer(), id.length(), &exc),
                            exc);
  }
  ObjectId* servant_to_id(Servant servant) {
    rorb_bytes id{};
    rustorb::classic::Exc exc;
    Handle s(servant);
    rustorb::classic::check(rorb_poa_servant_to_id(p_, s.h, &id, &exc), exc);
    return take_id(id);
  }
  CORBA::Object_ptr servant_to_reference(Servant servant) {
    rorb_object* o = nullptr;
    rustorb::classic::Exc exc;
    Handle s(servant);
    rustorb::classic::check(rorb_poa_servant_to_reference(p_, s.h, &o, &exc), exc);
    if (ins_orb_) {
      CORBA::Object_var plain = CORBA::Object::_rorb_from_handle(o);
      ObjectId_var id = reference_to_id(plain);
      return CORBA::Object::_rorb_from_handle(ins_key(id.in()));
    }
    return CORBA::Object::_rorb_from_handle(o);
  }
  Servant reference_to_servant(CORBA::Object_ptr obj) {
    void* self = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_reference_to_servant(p_, handle_of(obj), &self, &exc), exc);
    return static_cast<Servant>(self);
  }
  ObjectId* reference_to_id(CORBA::Object_ptr obj) {
    rorb_bytes id{};
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_reference_to_id(p_, handle_of(obj), &id, &exc), exc);
    return take_id(id);
  }
  Servant id_to_servant(const ObjectId& id) {
    void* self = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_id_to_servant(p_, id.get_buffer(), id.length(), &self, &exc),
                            exc);
    return static_cast<Servant>(self);
  }
  CORBA::Object_ptr id_to_reference(const ObjectId& id) {
    rorb_object* o = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_id_to_reference(p_, id.get_buffer(), id.length(), &o, &exc),
                            exc);
    if (ins_orb_) {
      rorb_object_release(o);
      return CORBA::Object::_rorb_from_handle(ins_key(id));
    }
    return CORBA::Object::_rorb_from_handle(o);
  }
  CORBA::Object_ptr create_reference(const char* intf) {
    rorb_object* o = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_create_reference(p_, intf, std::strlen(intf), &o, &exc), exc);
    return CORBA::Object::_rorb_from_handle(o);
  }
  CORBA::Object_ptr create_reference_with_id(const ObjectId& id, const char* intf) {
    rorb_object* o = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_poa_create_reference_with_id(p_, id.get_buffer(), id.length(),
                                                              intf, std::strlen(intf), &o, &exc),
                            exc);
    return CORBA::Object::_rorb_from_handle(o);
  }

  rorb_poa* _rorb_poa() const { return p_; }

  // The POA of the initial reference "omniINSPOA" (OpenRTM-aist's name for
  // it): the object of each id it activates also answers to the id as a
  // simple object key, as in corbaloc::host:port/<id>, and its references
  // carry that key. orb is the ORB of the process (not taken).
  void _rorb_set_ins(rorb_orb* orb) { ins_orb_ = orb; }

 private:
  struct Handle {
    explicit Handle(Servant s) : h(s ? s->_rorb_servant() : nullptr) {
      if (!s) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
    }
    ~Handle() { rorb_servant_release(h); }
    rorb_servant* h;
  };
  // Registers the object of id under the key id; a new handle with that key.
  rorb_object* ins_key(const ObjectId& id) {
    rorb_object* o = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(
        rorb_poa_id_to_reference(p_, id.get_buffer(), id.length(), &o, &exc), exc);
    std::unique_ptr<rorb_object, void (*)(rorb_object*)> plain(o, rorb_object_release);
    rorb_object* keyed = nullptr;
    rustorb::classic::check(
        rorb_orb_register_object_key(ins_orb_, reinterpret_cast<const char*>(id.get_buffer()),
                                     id.length(), plain.get(), &keyed, &exc),
        exc);
    return keyed;
  }
  static rorb_object* handle_of(CORBA::Object_ptr obj) {
    if (!obj || !obj->_rorb_handle()) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
    return obj->_rorb_handle();
  }
  static ObjectId* take_id(rorb_bytes id) {
    ObjectId* r = new ObjectId(static_cast<CORBA::ULong>(id.len));
    r->length(static_cast<CORBA::ULong>(id.len));
    if (id.len) std::memcpy(r->get_buffer(), id.data, id.len);
    rorb_bytes_free(id);
    return r;
  }

  rorb_poa* p_;
  rorb_orb* ins_orb_ = nullptr;
};

#undef RUSTORB_CLASSIC_LOCAL_EXCEPTION

}  // namespace PortableServer

namespace rustorb {
namespace classic {

[[noreturn]] inline void throw_local(const rorb_exception& exc) {
  using PortableServer::POA;
  switch (exc.local) {
    case RORB_ADAPTER_ALREADY_EXISTS: throw POA::AdapterAlreadyExists();
    case RORB_ADAPTER_NON_EXISTENT: throw POA::AdapterNonExistent();
    case RORB_INVALID_POLICY: throw POA::InvalidPolicy(static_cast<CORBA::UShort>(exc.index));
    case RORB_SERVANT_ALREADY_ACTIVE: throw POA::ServantAlreadyActive();
    case RORB_OBJECT_ALREADY_ACTIVE: throw POA::ObjectAlreadyActive();
    case RORB_SERVANT_NOT_ACTIVE: throw POA::ServantNotActive();
    case RORB_OBJECT_NOT_ACTIVE: throw POA::ObjectNotActive();
    case RORB_WRONG_POLICY: throw POA::WrongPolicy();
    case RORB_WRONG_ADAPTER: throw POA::WrongAdapter();
    case RORB_ADAPTER_INACTIVE: throw PortableServer::POAManager::AdapterInactive();
    case RORB_NO_SERVANT: throw POA::NoServant();
    case RORB_INVALID_NAME: throw CORBA::ORB::InvalidName();
    case RORB_POLICY_ERROR:
      throw CORBA::PolicyError(static_cast<CORBA::PolicyErrorCode>(exc.index));
    default: throw CORBA::UNKNOWN(0, CORBA::COMPLETED_MAYBE);
  }
}

struct LocalThrowerInit {
  LocalThrowerInit() { local_thrower() = [](const rorb_exception& e) { throw_local(e); }; }
};
inline LocalThrowerInit local_thrower_init;

inline const rorb_servant_vtable* servant_vtable() {
  static const rorb_servant_vtable vtable = {
      [](void* self, const char* op, size_t len, rorb_in* in,
         rorb_server_reply* reply) -> rorb_status {
        try {
          return static_cast<PortableServer::ServantBase*>(self)->_rorb_dispatch(op, len, in,
                                                                                 reply);
        } catch (...) {
          return RORB_CALLBACK_FAILED;
        }
      },
      [](void* self, const char* id, size_t len) -> int32_t {
        try {
          std::string s(id, len);
          return static_cast<PortableServer::ServantBase*>(self)->_is_a(s.c_str()) ? 1 : 0;
        } catch (...) {
          return 0;
        }
      },
      [](void* self) { static_cast<PortableServer::ServantBase*>(self)->_add_ref(); },
      [](void* self) { static_cast<PortableServer::ServantBase*>(self)->_remove_ref(); },
  };
  return &vtable;
}

// The RootPOA object of the ORB (one per process, as the ORB).
inline PortableServer::POA_ptr& root_poa_slot() {
  static PortableServer::POA_ptr p = nullptr;
  return p;
}

}  // namespace classic
}  // namespace rustorb

namespace PortableServer {

inline rorb_servant* ServantBase::_rorb_servant() {
  const char* id = _rorb_repository_id();
  return rorb_servant_get(static_cast<void*>(this), id, std::strlen(id),
                          rustorb::classic::servant_vtable());
}

inline POA_ptr ServantBase::_default_POA() {
  rorb_poa* p = nullptr;
  rustorb::classic::Exc exc;
  rustorb::classic::check(rorb_default_root_poa(&p, &exc), exc);
  return new POA(p);
}

inline CORBA::Boolean ServantBase::_is_a(const char* repository_id) {
  return std::strcmp(repository_id, "IDL:omg.org/CORBA/Object:1.0") == 0 ||
         _rorb_is_a(repository_id);
}

inline rorb_object* ServantBase::_rorb_this() {
  rorb_servant* s = _rorb_servant();
  rorb_object* o = nullptr;
  if (rorb_servant_current_reference(s, &o)) {
    rorb_servant_release(s);
    return o;
  }
  rorb_servant_release(s);
  POA_var poa = _default_POA();
  CORBA::Object_var obj = poa->servant_to_reference(this);
  return obj->_rorb_clone_handle();
}

}  // namespace PortableServer

namespace CORBA {

inline Object_ptr ORB::resolve_initial_references(const char* name) {
  if (std::strcmp(name, "RootPOA") == 0) {
    rorb_poa* p = nullptr;
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_orb_root_poa(orb_, &p, &exc), exc);
    return new PortableServer::POA(p);
  }
  if (std::strcmp(name, "omniINSPOA") == 0) return _rorb_ins_poa();
  struct Found {
    Object_ptr obj = nullptr;
  } found;
  if (rorb_orb_resolve_local_initial_reference(
          orb_, name, std::strlen(name), &found, [](void* c, void* o) {
            static_cast<Found*>(c)->obj = Object::_duplicate(static_cast<Object_ptr>(o));
          })) {
    return found.obj;
  }
  rorb_object* h = nullptr;
  rustorb::classic::Exc exc;
  rorb_status st = rorb_orb_resolve_initial_references(orb_, name, std::strlen(name), &h, &exc);
  if (st == RORB_LOCAL_EXCEPTION && exc.local == RORB_INVALID_NAME) throw InvalidName();
  rustorb::classic::check(st, exc);
  return Object::_rorb_from_handle(h);
}

// The INS POA (resolve_initial_references("omniINSPOA")): a child of the
// RootPOA with USER_ID and its own POAManager, made the first time.
inline Object_ptr ORB::_rorb_ins_poa() {
  static std::mutex mutex;
  std::lock_guard<std::mutex> lock(mutex);
  struct Found {
    Object_ptr obj = nullptr;
  } found;
  const char* key = "rustorb.classic.INSPOA";
  if (rorb_orb_resolve_local_initial_reference(
          orb_, key, std::strlen(key), &found, [](void* c, void* o) {
            static_cast<Found*>(c)->obj = Object::_duplicate(static_cast<Object_ptr>(o));
          })) {
    return found.obj;
  }
  Object_var root_obj = resolve_initial_references("RootPOA");
  PortableServer::POA_var root = PortableServer::POA::_narrow(root_obj);
  PolicyList policies;
  policies.length(1);
  policies[0] = root->create_id_assignment_policy(PortableServer::USER_ID);
  PortableServer::POA_ptr ins = root->create_POA("omniINSPOA", nullptr, policies);
  ins->_rorb_set_ins(orb_);
  rustorb::classic::Exc exc;
  rustorb::classic::check(
      rorb_orb_register_local_initial_reference(
          orb_, key, std::strlen(key), Object::_duplicate(ins),
          [](void* o) { CORBA::release(static_cast<Object_ptr>(o)); }, &exc),
      exc);
  return ins;
}

}  // namespace CORBA

#endif  // RUSTORB_CLASSIC_PORTABLESERVER_H
