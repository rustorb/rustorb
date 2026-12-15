// rustorb classic C++ mapping: the Dynamic Invocation Interface and the
// Dynamic Skeleton Interface (CORBA::Request, NVList, NamedValue,
// ExceptionList, Environment, ServerRequest and
// PortableServer::DynamicImplementation), on the rorb_request and
// rorb_server_request functions of the C ABI. See docs/dii-dsi.md.
//
//   CORBA::Request_var req = obj->_request("divide");
//   req->add_in_arg() <<= (CORBA::Long)7;
//   req->add_in_arg() <<= (CORBA::Long)2;
//   req->add_out_arg().replace(CORBA::_tc_long, 0);  // only the type
//   req->set_return_type(CORBA::_tc_long);
//   req->exceptions()->add(InteropTest::_tc_DivideByZero);
//   req->invoke();
//   if (CORBA::Exception* e = req->env()->exception()) { ... }
//   CORBA::Long q = 0;
//   req->return_value() >>= q;
//
// What a call raises is not thrown: invoke and get_response put it in the
// request's env() (a user exception of the exception list as a
// CORBA::UnknownUserException holding it; one not in the list is UNKNOWN,
// minor 0x4f4d0001). Using the API in the wrong order (get_response
// before send_deferred, say) is thrown, as BAD_INV_ORDER.
//
// Ownership is that of the mapping: the NamedValues of an NVList, the
// TypeCodes of an ExceptionList and what the accessors of a Request
// return stay owned by their list or request; ServerRequest::arguments
// takes the NVList it is given.
//
// Contexts (CORBA::Context, ContextList) are not supported: NO_IMPLEMENT.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_DETAIL_DII_H
#define RUSTORB_CLASSIC_DETAIL_DII_H

#include <chrono>
#include <thread>

// _duplicate and _nil of a pseudo object T of this file.
#define RUSTORB_CLASSIC_PSEUDO(T)                \
  static T##_ptr _duplicate(T##_ptr p) {         \
    if (p) p->_rorb_ref();                       \
    return p;                                    \
  }                                              \
  static T##_ptr _nil() { return nullptr; }

#define RUSTORB_CLASSIC_DII_EXCEPTION(NAME, ID)              \
  void _raise() const override { throw *this; }              \
  const char* _name() const override { return #NAME; }       \
  const char* _rep_id() const override { return ID; }

namespace CORBA {

// The modes of an argument (and of a parameter of a DSI servant).
const Flags ARG_IN = 1;
const Flags ARG_OUT = 2;
const Flags ARG_INOUT = 3;

// Raised by NVList and ExceptionList for an index out of range.
class Bounds : public UserException {
 public:
  RUSTORB_CLASSIC_DII_EXCEPTION(Bounds, "IDL:omg.org/CORBA/Bounds:1.0")
  static Bounds* _downcast(Exception* e) { return dynamic_cast<Bounds*>(e); }
};

// A user exception in an any: the DII reports the user exceptions of its
// calls as one, and a DSI servant may throw one from invoke to reply with
// the exception it holds.
class UnknownUserException : public UserException {
 public:
  UnknownUserException() = default;
  explicit UnknownUserException(const Any& exception) : exception_(exception) {}
  Any& exception() { return exception_; }
  const Any& exception() const { return exception_; }
  RUSTORB_CLASSIC_DII_EXCEPTION(UnknownUserException,
                                "IDL:omg.org/CORBA/UnknownUserException:1.0")
  static UnknownUserException* _downcast(Exception* e) {
    return dynamic_cast<UnknownUserException*>(e);
  }
  static const UnknownUserException* _downcast(const Exception* e) {
    return dynamic_cast<const UnknownUserException*>(e);
  }

 private:
  Any exception_;
};

// Holds the exception of a call (Request::env()).
class Environment : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(Environment)
  Environment() = default;
  ~Environment() override { delete exc_; }

  // Takes e.
  void exception(Exception* e) {
    std::lock_guard<std::mutex> lock(mutex_);
    if (e != exc_) delete exc_;
    exc_ = e;
  }
  // The exception, owned by the environment; null if there is none.
  Exception* exception() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return exc_;
  }
  void clear() { exception(nullptr); }

 private:
  mutable std::mutex mutex_;
  Exception* exc_ = nullptr;
};
typedef ObjVar<Environment> Environment_var;
typedef ObjOut<Environment> Environment_out;

// Contexts are not supported: there is no way to make one.
class Context : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(Context)

 protected:
  Context() = default;
};
typedef ObjVar<Context> Context_var;
typedef ObjOut<Context> Context_out;

class ContextList : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(ContextList)

 protected:
  ContextList() = default;
};
typedef ObjVar<ContextList> ContextList_var;
typedef ObjOut<ContextList> ContextList_out;

// An argument: a name, a value and a mode (ARG_IN, ARG_OUT or ARG_INOUT).
// The value of an out argument gives only its type until the call.
class NamedValue : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(NamedValue)
  // Takes value.
  NamedValue(const char* name, Any* value, Flags flags)
      : name_(name ? name : ""), value_(value ? value : new Any), flags_(flags) {}
  ~NamedValue() override { delete value_; }

  const char* name() const { return name_.in(); }
  // Owned by the NamedValue.
  Any* value() const { return value_; }
  Flags flags() const { return flags_; }

 private:
  String_var name_;
  Any* value_;
  Flags flags_;
};
typedef ObjVar<NamedValue> NamedValue_var;
typedef ObjOut<NamedValue> NamedValue_out;

// A list of arguments (or of parameters, for a DSI servant). The
// NamedValues add and item return belong to the list.
class NVList : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(NVList)
  NVList() = default;
  ~NVList() override {
    for (NamedValue_ptr nv : items_) CORBA::release(nv);
  }

  ULong count() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return static_cast<ULong>(items_.size());
  }
  NamedValue_ptr add(Flags flags) { return push(new NamedValue("", new Any, flags)); }
  NamedValue_ptr add_item(const char* item_name, Flags flags) {
    return push(new NamedValue(item_name, new Any, flags));
  }
  NamedValue_ptr add_value(const char* item_name, const Any& value, Flags flags) {
    return push(new NamedValue(item_name, new Any(value), flags));
  }
  // Take item_name (and value).
  NamedValue_ptr add_item_consume(char* item_name, Flags flags) {
    String_var keep(item_name);
    return add_item(item_name, flags);
  }
  NamedValue_ptr add_value_consume(char* item_name, Any* value, Flags flags) {
    String_var keep(item_name);
    return push(new NamedValue(item_name, value, flags));
  }
  NamedValue_ptr item(ULong index) {
    std::lock_guard<std::mutex> lock(mutex_);
    if (index >= items_.size()) throw Bounds();
    return items_[index];
  }
  void remove(ULong index) {
    NamedValue_ptr nv;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      if (index >= items_.size()) throw Bounds();
      nv = items_[index];
      items_.erase(items_.begin() + index);
    }
    CORBA::release(nv);
  }

  // The items, in order, each a new reference.
  std::vector<NamedValue_var> _rorb_items() const {
    std::lock_guard<std::mutex> lock(mutex_);
    std::vector<NamedValue_var> r;
    for (NamedValue_ptr nv : items_) r.push_back(NamedValue::_duplicate(nv));
    return r;
  }

 private:
  NamedValue_ptr push(NamedValue_ptr nv) {
    std::lock_guard<std::mutex> lock(mutex_);
    items_.push_back(nv);
    return nv;
  }

  mutable std::mutex mutex_;
  std::vector<NamedValue_ptr> items_;
};
typedef ObjVar<NVList> NVList_var;
typedef ObjOut<NVList> NVList_out;

// The user exceptions an operation may raise, by TypeCode. The TypeCodes
// item returns belong to the list.
class ExceptionList : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(ExceptionList)
  ExceptionList() = default;
  ~ExceptionList() override {
    for (TypeCode_ptr tc : items_) CORBA::release(tc);
  }

  ULong count() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return static_cast<ULong>(items_.size());
  }
  void add(TypeCode_ptr exc) { add_consume(TypeCode::_duplicate(exc)); }
  // Takes exc.
  void add_consume(TypeCode_ptr exc) {
    if (!exc) throw BAD_PARAM(0, COMPLETED_NO);
    std::lock_guard<std::mutex> lock(mutex_);
    items_.push_back(exc);
  }
  TypeCode_ptr item(ULong index) {
    std::lock_guard<std::mutex> lock(mutex_);
    if (index >= items_.size()) throw Bounds();
    return items_[index];
  }
  void remove(ULong index) {
    TypeCode_ptr tc;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      if (index >= items_.size()) throw Bounds();
      tc = items_[index];
      items_.erase(items_.begin() + index);
    }
    CORBA::release(tc);
  }

  // The TypeCodes, each a new reference.
  std::vector<TypeCode_var> _rorb_items() const {
    std::lock_guard<std::mutex> lock(mutex_);
    std::vector<TypeCode_var> r;
    for (TypeCode_ptr tc : items_) r.push_back(TypeCode::_duplicate(tc));
    return r;
  }

 private:
  mutable std::mutex mutex_;
  std::vector<TypeCode_ptr> items_;
};
typedef ObjVar<ExceptionList> ExceptionList_var;
typedef ObjOut<ExceptionList> ExceptionList_out;

}  // namespace CORBA

namespace rustorb {
namespace classic {

// The TypeCode of the system exception CORBA::name.
inline rorb_typecode* tc_system_exception(const char* name) {
  std::string id = std::string("IDL:omg.org/CORBA/") + name + ":1.0";
  CORBA::TypeCode_var status =
      tc_var(tc_enum("IDL:omg.org/CORBA/CompletionStatus:1.0", "CompletionStatus",
                     {"COMPLETED_YES", "COMPLETED_NO", "COMPLETED_MAYBE"}));
  return tc_struct(true, id.c_str(), name,
                   {{"minor", CORBA::_tc_ulong}, {"completed", status.in()}});
}

}  // namespace classic
}  // namespace rustorb

namespace CORBA {

// A system exception in an any (for ServerRequest::set_exception, say).
inline void operator<<=(Any& a, const SystemException& e) {
  TypeCode_var tc = new TypeCode(rustorb::classic::tc_system_exception(e._name()));
  a._rorb_insert(tc.in(), e, [](rorb_out* out, const SystemException& x) {
    rustorb::classic::cdr::write(out, x.minor());
    rustorb::classic::cdr::write(out, static_cast<ULong>(x.completed()));
  });
}

}  // namespace CORBA

namespace rustorb {
namespace classic {

struct RequestDeleter {
  void operator()(rorb_request* r) const noexcept { rorb_request_release(r); }
};
using RequestHandle = std::unique_ptr<rorb_request, RequestDeleter>;

// The type of a, as a TypeCode of the core (a new reference).
inline rorb_typecode* any_type(const CORBA::Any& a) { return rorb_any_type(a._rorb_any()); }

}  // namespace classic
}  // namespace rustorb

namespace CORBA {

// A call whose operation, arguments, result type and user exceptions are
// given at run time (Object::_request, _create_request).
//
// After invoke (or send_deferred and get_response) the out and inout
// arguments hold the values the server sent back and return_value() the
// result; or env() holds the exception of the call. A request may be sent
// again once its call has ended.
class Request : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(Request)

  // Does not take the lists (nil: empty ones, and a void result).
  Request(Object_ptr target, const char* operation, NVList_ptr arguments, NamedValue_ptr result,
          ExceptionList_ptr exceptions)
      : target_(Object::_duplicate(target)),
        operation_(operation ? operation : ""),
        arguments_(arguments ? NVList::_duplicate(arguments) : new NVList),
        result_(result ? NamedValue::_duplicate(result) : new NamedValue("", new Any, 0)),
        exceptions_(exceptions ? ExceptionList::_duplicate(exceptions) : new ExceptionList),
        env_(new Environment) {
    TypeCode_var tc = result_->value()->type();
    if (tc->kind() == tk_null) set_return_type(_tc_void);
  }

  // These belong to the request.
  Object_ptr target() const { return target_.in(); }
  const char* operation() const { return operation_.in(); }
  NVList_ptr arguments() { return arguments_.in(); }
  NamedValue_ptr result() { return result_.in(); }
  Environment_ptr env() { return env_.in(); }
  ExceptionList_ptr exceptions() { return exceptions_.in(); }
  ContextList_ptr contexts() { throw NO_IMPLEMENT(0, COMPLETED_NO); }
  Context_ptr ctx() const { throw NO_IMPLEMENT(0, COMPLETED_NO); }
  void ctx(Context_ptr) { throw NO_IMPLEMENT(0, COMPLETED_NO); }

  // Adds an argument and returns its value, to set with <<= (for an out
  // argument, a value of its type, or replace(tc, 0) for the type alone).
  Any& add_in_arg() { return add("", ARG_IN); }
  Any& add_in_arg(const char* name) { return add(name, ARG_IN); }
  Any& add_inout_arg() { return add("", ARG_INOUT); }
  Any& add_inout_arg(const char* name) { return add(name, ARG_INOUT); }
  Any& add_out_arg() { return add("", ARG_OUT); }
  Any& add_out_arg(const char* name) { return add(name, ARG_OUT); }

  // The type of the return value (void until set).
  void set_return_type(TypeCode_ptr tc) { result_->value()->replace(tc, nullptr); }
  Any& return_value() { return *result_->value(); }

  void invoke() {
    env_->clear();
    try {
      rustorb::classic::RequestHandle h = make();
      rustorb::classic::Exc exc;
      rorb_status status = rorb_request_invoke(h.get(), &exc);
      take(h.get(), status, exc);
    } catch (const SystemException& e) {
      env_->exception(copy(e));
    }
  }

  void send_oneway() {
    env_->clear();
    try {
      rustorb::classic::RequestHandle h = make();
      rustorb::classic::Exc exc;
      rustorb::classic::check(rorb_request_send_oneway(h.get(), &exc), exc);
    } catch (const SystemException& e) {
      env_->exception(copy(e));
    }
  }

  // Sends the request without waiting: poll_response and get_response
  // then take the response. BAD_INV_ORDER while one is outstanding.
  void send_deferred() {
    std::lock_guard<std::mutex> lock(mutex_);
    if (deferred_) throw BAD_INV_ORDER(0, COMPLETED_NO);
    env_->clear();
    deferred_ = true;
    try {
      rustorb::classic::RequestHandle h = make();
      rustorb::classic::Exc exc;
      rustorb::classic::check(rorb_request_send_deferred(h.get(), &exc), exc);
      pending_ = std::move(h);
    } catch (const SystemException& e) {
      // get_response reports it.
      env_->exception(copy(e));
    }
  }

  // Whether the response has arrived (BAD_INV_ORDER when nothing was sent
  // deferred).
  Boolean poll_response() {
    std::lock_guard<std::mutex> lock(mutex_);
    if (!deferred_) throw BAD_INV_ORDER(0, COMPLETED_NO);
    if (!pending_) return true;
    int32_t ready = 0;
    rustorb::classic::Exc exc;
    if (rorb_request_poll_response(pending_.get(), &ready, &exc) != RORB_OK) return true;
    return ready != 0;
  }

  // Waits for the response and takes it, as invoke does.
  void get_response() {
    rustorb::classic::RequestHandle h;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      if (!deferred_) throw BAD_INV_ORDER(0, COMPLETED_NO);
      deferred_ = false;
      h = std::move(pending_);
    }
    if (!h) return;  // sending failed: env() has the exception
    try {
      rustorb::classic::Exc exc;
      rorb_status status = rorb_request_get_response(h.get(), &exc);
      take(h.get(), status, exc);
    } catch (const SystemException& e) {
      env_->exception(copy(e));
    }
  }

 private:
  Any& add(const char* name, Flags flags) { return *arguments_->add_item(name, flags)->value(); }

  static Exception* copy(const SystemException& e) {
    return rustorb::classic::make_system(e._name(), e.minor(), e.completed());
  }

  // A request of the C ABI with the arguments, result type and
  // exceptions as they are now.
  rustorb::classic::RequestHandle make() const {
    rorb_object* target = target_.in() ? target_->_rorb_handle() : nullptr;
    if (!target) throw NO_IMPLEMENT(0, COMPLETED_NO);
    rorb_request* raw = nullptr;
    rustorb::classic::Exc exc;
    const char* op = operation_.in();
    rustorb::classic::check(rorb_request_new(target, op, std::strlen(op), &raw, &exc), exc);
    rustorb::classic::RequestHandle h(raw);
    for (const auto& nv : arguments_->_rorb_items()) {
      const char* name = nv->name();
      rustorb::classic::check(rorb_request_add_arg(h.get(), name, std::strlen(name),
                                                   nv->flags() & 3, nv->value()->_rorb_any(),
                                                   &exc),
                              exc);
    }
    {
      rorb_typecode* tc = rustorb::classic::any_type(*result_->value());
      rorb_request_set_return_type(h.get(), tc);
      rorb_tc_release(tc);
    }
    for (const auto& tc : exceptions_->_rorb_items()) {
      rorb_request_add_exception(h.get(), tc.in()->_rorb_tc());
    }
    return h;
  }

  // Takes the outcome of a call: the values received, or the exception.
  void take(rorb_request* h, rorb_status status, rustorb::classic::Exc& exc) {
    if (status == RORB_USER_EXCEPTION) {
      Any a;
      a._rorb_set(rorb_request_exception(h));
      env_->exception(new UnknownUserException(a));
      return;
    }
    rustorb::classic::check(status, exc);
    std::vector<NamedValue_var> items = arguments_->_rorb_items();
    for (size_t i = 0; i < items.size(); ++i) {
      if ((items[i]->flags() & 3) == ARG_IN) continue;
      rorb_any* a = rorb_request_argument(h, i);
      if (a) items[i]->value()->_rorb_set(a);
    }
    result_->value()->_rorb_set(rorb_request_result(h));
  }

  Object_var target_;
  String_var operation_;
  NVList_var arguments_;
  NamedValue_var result_;
  ExceptionList_var exceptions_;
  Environment_var env_;
  std::mutex mutex_;
  // Sent deferred, until get_response; pending_ is null if sending failed.
  bool deferred_ = false;
  rustorb::classic::RequestHandle pending_;
};
typedef ObjVar<Request> Request_var;

class ServerRequest;
typedef ServerRequest* ServerRequest_ptr;

}  // namespace CORBA

namespace PortableServer {
class DynamicImplementation;
}

namespace CORBA {

// A request to a PortableServer::DynamicImplementation, given to its
// invoke (it belongs to the ORB). The calls go in this order: arguments
// once (again is BAD_INV_ORDER), then set_result or set_exception. A
// system exception thrown from invoke is the reply.
class ServerRequest : public Object {
 public:
  RUSTORB_CLASSIC_PSEUDO(ServerRequest)

  const char* operation() const { return operation_.c_str(); }
  // The name of the operation 1.1 of the mapping used.
  const char* op_name() const { return operation(); }

  // Reads the in and inout arguments into parameters, whose anys give the
  // types (their values are ignored) and modes of the operation's
  // parameters, in order, and takes parameters. The servant then sets the
  // values of the out and inout items (of their types, else the reply is
  // BAD_PARAM). Arguments that do not fit the types are MARSHAL.
  void arguments(NVList_ptr& parameters) {
    NVList_var params = parameters;  // taken
    if (!parameters) throw BAD_PARAM(0, COMPLETED_NO);
    std::lock_guard<std::mutex> lock(mutex_);
    if (params_.in()) throw BAD_INV_ORDER(0, COMPLETED_NO);
    std::vector<NamedValue_var> items = parameters->_rorb_items();
    rustorb::classic::Exc exc;
    for (const auto& nv : items) {
      const char* name = nv->name();
      rorb_typecode* tc = rustorb::classic::any_type(*nv->value());
      rorb_status status = rorb_server_request_add_param(handle_, name, std::strlen(name),
                                                         nv->flags() & 3, tc, &exc);
      rorb_tc_release(tc);
      rustorb::classic::check(status, exc);
    }
    rustorb::classic::check(rorb_server_request_arguments(handle_, &exc), exc);
    for (size_t i = 0; i < items.size(); ++i) {
      if ((items[i]->flags() & 3) == ARG_OUT) continue;
      rorb_any* a = rorb_server_request_argument(handle_, i);
      if (a) items[i]->value()->_rorb_set(a);
    }
    params_ = params._retn();
  }

  Context_ptr ctx() { throw NO_IMPLEMENT(0, COMPLETED_NO); }

  void set_result(const Any& value) {
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_server_request_set_result(handle_, value._rorb_any(), &exc), exc);
  }

  // value: an any of a user exception, or of a system exception (the
  // reply is then that system exception).
  void set_exception(const Any& value) {
    std::lock_guard<std::mutex> lock(mutex_);
    if (SystemException* sys = system_exception(value)) {
      system_.reset(sys);
      return;
    }
    rustorb::classic::Exc exc;
    rustorb::classic::check(
        rorb_server_request_set_exception(handle_, value._rorb_any(), &exc), exc);
    raised_ = true;
  }

 private:
  friend class PortableServer::DynamicImplementation;

  // Takes handle.
  ServerRequest(rorb_server_request* handle, const char* op, size_t len)
      : handle_(handle), operation_(op, len) {}
  ~ServerRequest() override { rorb_server_request_release(handle_); }

  // The system exception in a, or null.
  static SystemException* system_exception(const Any& a) {
    rorb_typecode* t = rustorb::classic::any_type(a);
    std::unique_ptr<rorb_typecode, void (*)(rorb_typecode*)> tc(t, rorb_tc_release);
    if (rorb_tc_kind(t) != RORB_TK_EXCEPT) return nullptr;
    const char* id = nullptr;
    size_t len = 0;
    rustorb::classic::Exc exc;
    if (rorb_tc_id(t, &id, &len, &exc) != RORB_OK) return nullptr;
    std::string s(id, len);
    const std::string prefix = "IDL:omg.org/CORBA/";
    if (s.compare(0, prefix.size(), prefix) != 0) return nullptr;
    struct Body {
      ULong minor = 0;
      ULong completed = 0;
    } body;
    if (!a._rorb_extract(TypeCode_var(a.type()).in(), body, [](rorb_in* in, Body& b) {
          rustorb::classic::cdr::read(in, b.minor);
          rustorb::classic::cdr::read(in, b.completed);
        })) {
      return nullptr;
    }
    return rustorb::classic::make_system(s.substr(prefix.size(), s.rfind(':') - prefix.size()),
                                         body.minor,
                                         static_cast<CompletionStatus>(body.completed));
  }

  // Writes the reply (after invoke): the out and inout values of the
  // parameters first.
  void reply(rorb_server_reply* reply) {
    NVList_ptr params = nullptr;
    bool raised = false;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      if (system_) system_->_raise();
      params = params_.in();
      raised = raised_;
    }
    rustorb::classic::Exc exc;
    if (params && !raised) {
      std::vector<NamedValue_var> items = params->_rorb_items();
      for (size_t i = 0; i < items.size(); ++i) {
        if ((items[i]->flags() & 3) == ARG_IN) continue;
        rustorb::classic::check(
            rorb_server_request_set_argument(handle_, i, items[i]->value()->_rorb_any(), &exc),
            exc);
      }
    }
    rustorb::classic::check(rorb_server_request_reply(handle_, reply, &exc), exc);
  }

  rorb_server_request* handle_;
  std::string operation_;
  std::mutex mutex_;
  NVList_var params_;
  bool raised_ = false;
  std::unique_ptr<SystemException> system_;
};

// --- Object and ORB --------------------------------------------------------------

inline Request_ptr Object::_request(const char* operation) {
  if (!handle_) throw NO_IMPLEMENT(0, COMPLETED_NO);
  return new Request(this, operation, nullptr, nullptr, nullptr);
}

inline void Object::_create_request(Context_ptr ctx, const char* operation, NVList_ptr arg_list,
                                    NamedValue_ptr result, Request_out request,
                                    Flags req_flags) {
  _create_request(ctx, operation, arg_list, result, nullptr, nullptr, request, req_flags);
}

inline void Object::_create_request(Context_ptr ctx, const char* operation, NVList_ptr arg_list,
                                    NamedValue_ptr result, ExceptionList_ptr exclist,
                                    ContextList_ptr ctxlist, Request_out request,
                                    Flags req_flags) {
  (void)req_flags;
  if (ctx || ctxlist) throw NO_IMPLEMENT(0, COMPLETED_NO);
  if (!handle_) throw NO_IMPLEMENT(0, COMPLETED_NO);
  request = new Request(this, operation, arg_list, result, exclist);
}

inline void ORB::create_list(Long count, NVList_out new_list) {
  if (count < 0) throw BAD_PARAM(0, COMPLETED_NO);
  new_list = new NVList;
}
template <typename T>
void ORB::create_operation_list(typename std::common_type<T>::type* oper,
                                NVList_out new_list) {
  if (!oper) throw BAD_PARAM(0, COMPLETED_NO);
  std::unique_ptr<std::remove_pointer_t<decltype(oper->params())>> params(oper->params());
  NVList_var list = new NVList;
  for (ULong i = 0; i < params->length(); ++i) {
    const auto& p = (*params)[i];
    // ParameterMode: PARAM_IN, PARAM_OUT, PARAM_INOUT.
    Flags flags = p.mode == 1 ? ARG_OUT : p.mode == 2 ? ARG_INOUT : ARG_IN;
    list->add_value(p.name, Any(p.type.in(), nullptr), flags);
  }
  new_list = list._retn();
}
inline void ORB::create_named_value(NamedValue_out nv) { nv = new NamedValue("", new Any, 0); }
inline void ORB::create_exception_list(ExceptionList_out list) { list = new ExceptionList; }
inline void ORB::create_environment(Environment_out env) { env = new Environment; }
inline void ORB::create_context_list(ContextList_out) { throw NO_IMPLEMENT(0, COMPLETED_NO); }
inline void ORB::get_default_context(Context_out) { throw NO_IMPLEMENT(0, COMPLETED_NO); }

}  // namespace CORBA

namespace rustorb {
namespace classic {

// The requests of ORB::send_multiple_requests_deferred whose responses
// have not been taken (one ORB per process).
struct DeferredRequests {
  std::mutex mutex;
  std::vector<CORBA::Request_var> requests;
};
inline DeferredRequests& deferred_requests() {
  static DeferredRequests d;
  return d;
}

}  // namespace classic
}  // namespace rustorb

namespace CORBA {

inline void ORB::send_multiple_requests_oneway(const RequestSeq& req) {
  for (ULong i = 0; i < req.length(); ++i) req[i]->send_oneway();
}

inline void ORB::send_multiple_requests_deferred(const RequestSeq& req) {
  auto& d = rustorb::classic::deferred_requests();
  std::lock_guard<std::mutex> lock(d.mutex);
  for (ULong i = 0; i < req.length(); ++i) {
    req[i]->send_deferred();
    d.requests.push_back(Request::_duplicate(req[i].in()));
  }
}

inline Boolean ORB::poll_next_response() {
  auto& d = rustorb::classic::deferred_requests();
  std::lock_guard<std::mutex> lock(d.mutex);
  for (auto& r : d.requests) {
    if (r->poll_response()) return true;
  }
  return false;
}

// Waits for a response of the requests of send_multiple_requests_deferred
// (looking every millisecond) and gives its request, whose get_response
// then takes it at once. BAD_INV_ORDER when none is outstanding.
inline void ORB::get_next_response(Request_out req) {
  auto& d = rustorb::classic::deferred_requests();
  for (;;) {
    {
      std::lock_guard<std::mutex> lock(d.mutex);
      if (d.requests.empty()) throw BAD_INV_ORDER(0, COMPLETED_NO);
      for (auto it = d.requests.begin(); it != d.requests.end(); ++it) {
        if ((*it)->poll_response()) {
          req = it->_retn();
          d.requests.erase(it);
          return;
        }
      }
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
}

}  // namespace CORBA

namespace PortableServer {

// A servant that handles every operation itself, from a
// CORBA::ServerRequest (the DSI). Its references have the repository id
// _primary_interface gives (called once, with an empty id and a nil POA);
// _is_a answers for it (override _is_a for base interfaces). A system
// exception thrown from invoke is the reply; so is the user exception of
// a CORBA::UnknownUserException. Other exceptions are UNKNOWN.
class DynamicImplementation : public virtual ServantBase {
 public:
  virtual void invoke(CORBA::ServerRequest_ptr request) = 0;
  virtual char* _primary_interface(const ObjectId& oid, POA_ptr poa) = 0;

  // The object of the running request for this servant, or the servant
  // activated implicitly in _default_POA().
  CORBA::Object_ptr _this() { return CORBA::Object::_rorb_from_handle(_rorb_this()); }

  const char* _rorb_repository_id() const override {
    std::call_once(primary_once_, [this] {
      ObjectId none;
      primary_ = const_cast<DynamicImplementation*>(this)->_primary_interface(none, nullptr);
    });
    return primary_.in() ? primary_.in() : "";
  }
  CORBA::Boolean _rorb_is_a(const char* id) const override {
    return std::strcmp(id, _rorb_repository_id()) == 0;
  }

  rorb_status _rorb_dispatch(const char* op, size_t len, rorb_in* in,
                             rorb_server_reply* reply) override {
    return rustorb::classic::upcall(reply, [&]() -> rorb_status {
      rorb_server_request* h = nullptr;
      rustorb::classic::Exc exc;
      rustorb::classic::check(rorb_server_request_new(in, op, len, &h, &exc), exc);
      CORBA::ObjVar<CORBA::ServerRequest> request = new CORBA::ServerRequest(h, op, len);
      try {
        invoke(request.in());
      } catch (const CORBA::UnknownUserException& e) {
        request->set_exception(e.exception());
      }
      request->reply(reply);
      return RORB_OK;
    });
  }

 protected:
  DynamicImplementation() = default;

 private:
  mutable std::once_flag primary_once_;
  mutable CORBA::String_var primary_;
};

}  // namespace PortableServer

#undef RUSTORB_CLASSIC_PSEUDO
#undef RUSTORB_CLASSIC_DII_EXCEPTION

#endif  // RUSTORB_CLASSIC_DETAIL_DII_H
