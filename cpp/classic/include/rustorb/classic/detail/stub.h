// rustorb classic C++ mapping: what the generated stubs and skeletons use
// to invoke operations and dispatch requests. Not an application API.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_DETAIL_STUB_H
#define RUSTORB_CLASSIC_DETAIL_STUB_H

#include <exception>
#include <string_view>

namespace rustorb {
namespace classic {

// --- client side -------------------------------------------------------------

template <typename E> bool take_user_exception(std::exception_ptr& error, std::string_view id,
                                               rorb_in* in) {
  if (id != E::_PD_repoId) return false;
  E e;
  cdr::codec<E>::read(in, e);
  error = std::make_exception_ptr(e);
  return true;
}

template <typename... Excs> rorb_status take_user_exceptions(std::exception_ptr& error,
                                                              std::string_view id, rorb_in* in) {
  bool taken = (take_user_exception<Excs>(error, id, in) || ... || false);
  (void)id;
  (void)in;
  return taken ? RORB_USER_EXCEPTION : RORB_SYSTEM_EXCEPTION;
}

// Invokes op on self: write(rorb_out*) writes the in and inout arguments
// (it may run more than once), read(rorb_in*) reads the result and the
// inout and out arguments. Excs are the user exceptions the operation
// raises. Throws what the call raised.
template <typename... Excs, typename W, typename R>
void invoke(CORBA::Object* self, const char* op, bool oneway, const W& write, const R& read) {
  struct Ctx {
    const W* write;
    const R* read;
    std::exception_ptr error;
  } ctx{&write, &read, nullptr};
  rorb_invocation inv{};
  inv.operation = op;
  inv.operation_len = std::strlen(op);
  inv.oneway = oneway ? 1 : 0;
  inv.timeout_us = -1;
  inv.context = &ctx;
  inv.write_args = [](void* c, rorb_out* out) -> rorb_status {
    auto* x = static_cast<Ctx*>(c);
    try {
      (*x->write)(out);
      return RORB_OK;
    } catch (...) {
      x->error = std::current_exception();
      return RORB_CALLBACK_FAILED;
    }
  };
  inv.read_reply = [](void* c, rorb_in* in) -> rorb_status {
    auto* x = static_cast<Ctx*>(c);
    try {
      (*x->read)(in);
      return RORB_OK;
    } catch (...) {
      x->error = std::current_exception();
      return RORB_CALLBACK_FAILED;
    }
  };
  inv.read_user_exception = [](void* c, const char* id, size_t len, rorb_in* in) -> rorb_status {
    auto* x = static_cast<Ctx*>(c);
    try {
      return take_user_exceptions<Excs...>(x->error, std::string_view(id, len), in);
    } catch (...) {
      x->error = std::current_exception();
      return RORB_CALLBACK_FAILED;
    }
  };
  rorb_object* handle = self ? self->_rorb_handle() : nullptr;
  if (!handle) throw CORBA::INV_OBJREF(0, CORBA::COMPLETED_NO);
  Exc exc;
  rorb_status status = rorb_object_invoke(handle, &inv, &exc);
  if (status == RORB_OK) return;
  if ((status == RORB_USER_EXCEPTION || status == RORB_CALLBACK_FAILED) && ctx.error) {
    std::rethrow_exception(ctx.error);
  }
  check(status, exc);
}

struct no_args {
  void operator()(rorb_out*) const {}
};
struct no_results {
  void operator()(rorb_in*) const {}
};

// _narrow of the generated interface T: the same object if it is already
// a T, else a new T on the same core handle if the object is a T (asked
// remotely unless its type id says so).
template <typename T> T* narrow(CORBA::Object_ptr obj, bool check_type = true) {
  if (!obj) return nullptr;
  if (T* t = dynamic_cast<T*>(obj)) return T::_duplicate(t);
  rorb_object* h = obj->_rorb_handle();
  if (!h) return nullptr;
  if (check_type) {
    size_t len = 0;
    const char* tid = rorb_object_type_id(h, &len);
    bool same = tid && std::string_view(tid, len) == T::_PD_repoId;
    if (!same && !obj->_is_a(T::_PD_repoId)) return nullptr;
  }
  return T::_rorb_from_handle(rorb_object_clone(h));
}

// --- server side ---------------------------------------------------------------

inline rorb_status reply_system_exception(rorb_server_reply* reply,
                                          const CORBA::SystemException& e) {
  const char* id = e._rep_id();
  rorb_server_reply_system_exception(reply, id, std::strlen(id), e.minor(),
                                     static_cast<uint32_t>(e.completed()));
  return RORB_SYSTEM_EXCEPTION;
}

// Marshals the results of an operation that has run: a system exception
// raised meanwhile is completed YES.
template <typename F> void write_results(const F& write) {
  try {
    write();
  } catch (CORBA::SystemException& e) {
    e.completed(CORBA::COMPLETED_YES);
    throw;
  }
}

template <typename E> void reply_user_exception(rorb_server_reply* reply, const E& e) {
  const char* id = E::_PD_repoId;
  write_results([&] {
    rorb_out* out = rorb_server_reply_user_exception(reply, id, std::strlen(id));
    cdr::codec<E>::write(out, e);
  });
}

inline rorb_status bad_operation(rorb_server_reply* reply) {
  return reply_system_exception(reply, CORBA::BAD_OPERATION(0x4f4d0002, CORBA::COMPLETED_NO));
}

// The value of an out argument or result of variable length the servant
// set: null is BAD_PARAM.
template <typename T> const T& deref(const T* p) {
  if (!p) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_YES);
  return *p;
}

// An array argument (a pointer to its first slice) as the array; null is
// BAD_PARAM.
template <typename A, typename S> const A& as_array(const S* s) {
  if (!s) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_YES);
  return *reinterpret_cast<const A*>(s);
}
template <typename A, typename S> A& as_array(S* s) {
  if (!s) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_YES);
  return *reinterpret_cast<A*>(s);
}

// Reads the arguments: a stream error is MARSHAL, completed NO.
inline void check_args(rorb_in* in) { check_in(in); }

// Runs the dispatch of a skeleton, turning what the servant throws into
// the reply: system exceptions as they are, undeclared user exceptions
// and other C++ exceptions as UNKNOWN.
template <typename F> rorb_status upcall(rorb_server_reply* reply, const F& body) noexcept {
  try {
    return body();
  } catch (const CORBA::SystemException& e) {
    return reply_system_exception(reply, e);
  } catch (const CORBA::UserException&) {
    return reply_system_exception(reply, CORBA::UNKNOWN(0x4f4d0001, CORBA::COMPLETED_MAYBE));
  } catch (const std::exception& e) {
    std::cerr << "rustorb: exception in a servant: " << e.what() << std::endl;
  } catch (...) {
    std::cerr << "rustorb: unknown exception in a servant" << std::endl;
  }
  return reply_system_exception(reply, CORBA::UNKNOWN(0, CORBA::COMPLETED_MAYBE));
}

}  // namespace classic
}  // namespace rustorb

#endif  // RUSTORB_CLASSIC_DETAIL_STUB_H
