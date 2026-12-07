// The rustorbcxx-dii implementation: the rustorb classic C++ client and
// server of this directory with every call of the basic suite made through
// the DII and the servant run through the DSI (cpp/classic, #287), as
// OpenRTM-aist's ORB-independent C API uses them.
//
// With RUSTORB_DII set, client.cc wraps the reference it tests in DiiEcho,
// whose operations build a CORBA::Request from the TypeCodes of their
// parameters, and server.cc activates DsiEcho: a
// PortableServer::DynamicImplementation that reads the arguments with
// CORBA::ServerRequest::arguments and calls the static servant's
// operation. The messages are those of the static stubs and skeletons.
// (The callback object of the client, and the calls the servant makes,
// stay static.)
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORBCXX_DII_ADAPTERS_H
#define RUSTORBCXX_DII_ADAPTERS_H

#include <cstdlib>
#include <string>

#include "InteropTestRC.h"
#include "echo_impl.h"

namespace dii {

inline bool enabled() {
  const char* v = std::getenv("RUSTORB_DII");
  return v && *v && std::string(v) != "0";
}

// --- anys ------------------------------------------------------------------------

inline void put(CORBA::Any& a, CORBA::Boolean v) { a <<= CORBA::Any::from_boolean(v); }
inline void put(CORBA::Any& a, CORBA::Octet v) { a <<= CORBA::Any::from_octet(v); }
inline void put(CORBA::Any& a, CORBA::Char v) { a <<= CORBA::Any::from_char(v); }
inline void put(CORBA::Any& a, CORBA::WChar v) { a <<= CORBA::Any::from_wchar(v); }
template <typename T> void put(CORBA::Any& a, const T& v) { a <<= v; }

inline bool take(const CORBA::Any& a, CORBA::Boolean& v) {
  return a >>= CORBA::Any::to_boolean(v);
}
inline bool take(const CORBA::Any& a, CORBA::Octet& v) { return a >>= CORBA::Any::to_octet(v); }
inline bool take(const CORBA::Any& a, CORBA::Char& v) { return a >>= CORBA::Any::to_char(v); }
inline bool take(const CORBA::Any& a, CORBA::WChar& v) { return a >>= CORBA::Any::to_wchar(v); }
template <typename T> bool take(const CORBA::Any& a, T& v) { return a >>= v; }

// The value of a basic type or enum in a (BAD_PARAM for another type).
template <typename T> T val(const CORBA::Any& a) {
  T v{};
  if (!take(a, v)) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  return v;
}
// The value of a constructed type in a, owned by a.
template <typename T> const T& ref(const CORBA::Any& a) {
  const T* p = nullptr;
  if (!(a >>= p)) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  return *p;
}
inline const char* str(const CORBA::Any& a) {
  const char* s = nullptr;
  if (!(a >>= s)) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  return s;
}
inline const CORBA::WChar* wstr(const CORBA::Any& a) {
  const CORBA::WChar* s = nullptr;
  if (!(a >>= s)) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  return s;
}
// Object references: a new reference.
template <typename T> T* obj(const CORBA::Any& a) {
  T* p = nullptr;
  if (!(a >>= p)) throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  return T::_duplicate(p);
}

// Arrays (the classic mapping has no _forany in rustorb): A is the array
// type, S its slice.
template <typename A, typename S> void put_array(CORBA::Any& a, CORBA::TypeCode_ptr tc,
                                                 const S* v) {
  a._rorb_insert(tc, *reinterpret_cast<const A*>(v));
}
template <typename A, typename S> void take_array(const CORBA::Any& a, CORBA::TypeCode_ptr tc,
                                                  S* v) {
  if (!a._rorb_extract(tc, *reinterpret_cast<A*>(v))) {
    throw CORBA::BAD_PARAM(0, CORBA::COMPLETED_NO);
  }
}

// --- the client side --------------------------------------------------------------

// A call of an operation through a CORBA::Request.
class Call {
 public:
  Call(CORBA::Object_ptr target, const char* op) : req_(target->_request(op)) {}

  CORBA::Any& in() { return req_->add_in_arg(); }
  CORBA::Any& inout() { return req_->add_inout_arg(); }
  Call& out(CORBA::TypeCode_ptr tc) {
    req_->add_out_arg().replace(tc, nullptr);
    return *this;
  }
  Call& returns(CORBA::TypeCode_ptr tc) {
    req_->set_return_type(tc);
    return *this;
  }
  Call& raises(CORBA::TypeCode_ptr tc) {
    req_->exceptions()->add(tc);
    return *this;
  }

  // Invokes; a system exception is thrown, a user exception goes to
  // throw_user (which throws it).
  template <typename F> Call& invoke(F throw_user) {
    req_->invoke();
    rethrow(throw_user);
    return *this;
  }
  Call& invoke() {
    return invoke([](const CORBA::Any&) {});
  }
  void oneway() {
    req_->send_oneway();
    rethrow([](const CORBA::Any&) {});
  }

  CORBA::Any& result() { return req_->return_value(); }
  CORBA::Any& arg(CORBA::ULong i) { return *req_->arguments()->item(i)->value(); }

 private:
  template <typename F> void rethrow(F throw_user) {
    CORBA::Exception* e = req_->env()->exception();
    if (!e) return;
    if (auto* u = CORBA::UnknownUserException::_downcast(e)) {
      throw_user(u->exception());
      throw CORBA::UNKNOWN(0, CORBA::COMPLETED_YES);
    }
    e->_raise();
  }

  CORBA::Request_var req_;
};

// Throws the user exception in a if it is an E.
template <typename E> void throw_if(const CORBA::Any& a) {
  const E* e = nullptr;
  if (a >>= e) throw E(*e);
}

// A proxy of InteropTest::Echo whose operations go through the DII.
class DiiEcho : public InteropTest::Echo {
 public:
  // Takes h.
  explicit DiiEcho(rorb_object* h) : CORBA::Object(h), InteropTest::Echo(h) {}

  // A DiiEcho for the object of ref (not taken), or nil.
  static InteropTest::Echo_ptr wrap(InteropTest::Echo_ptr ref) {
    if (CORBA::is_nil(ref)) return InteropTest::Echo::_nil();
    return new DiiEcho(rorb_object_clone(ref->_rorb_handle()));
  }

#define DII_ECHO(NAME, T, TC)                    \
  T NAME(T v) override {                         \
    Call c(this, #NAME);                         \
    put(c.in(), v);                              \
    c.returns(TC).invoke();                      \
    return val<T>(c.result());                   \
  }
  DII_ECHO(echo_boolean, CORBA::Boolean, CORBA::_tc_boolean)
  DII_ECHO(echo_octet, CORBA::Octet, CORBA::_tc_octet)
  DII_ECHO(echo_char, CORBA::Char, CORBA::_tc_char)
  DII_ECHO(echo_wchar, CORBA::WChar, CORBA::_tc_wchar)
  DII_ECHO(echo_short, CORBA::Short, CORBA::_tc_short)
  DII_ECHO(echo_ushort, CORBA::UShort, CORBA::_tc_ushort)
  DII_ECHO(echo_long, CORBA::Long, CORBA::_tc_long)
  DII_ECHO(echo_ulong, CORBA::ULong, CORBA::_tc_ulong)
  DII_ECHO(echo_longlong, CORBA::LongLong, CORBA::_tc_longlong)
  DII_ECHO(echo_ulonglong, CORBA::ULongLong, CORBA::_tc_ulonglong)
  DII_ECHO(echo_float, CORBA::Float, CORBA::_tc_float)
  DII_ECHO(echo_double, CORBA::Double, CORBA::_tc_double)
  DII_ECHO(echo_color, InteropTest::Color, InteropTest::_tc_Color)
#undef DII_ECHO

  char* echo_string(const char* v) override {
    Call c(this, "echo_string");
    c.in() <<= v;
    c.returns(CORBA::_tc_string).invoke();
    return CORBA::string_dup(str(c.result()));
  }
  CORBA::WChar* echo_wstring(const CORBA::WChar* v) override {
    Call c(this, "echo_wstring");
    c.in() <<= v;
    c.returns(CORBA::_tc_wstring).invoke();
    return CORBA::wstring_dup(wstr(c.result()));
  }
  InteropTest::Point echo_point(const InteropTest::Point& v) override {
    Call c(this, "echo_point");
    c.in() <<= v;
    c.returns(InteropTest::_tc_Point).invoke();
    return ref<InteropTest::Point>(c.result());
  }

#define DII_ECHO_VAR(NAME, T)                            \
  InteropTest::T* NAME(const InteropTest::T& v) override { \
    Call c(this, #NAME);                                 \
    c.in() <<= v;                                        \
    c.returns(InteropTest::_tc_##T).invoke();            \
    return new InteropTest::T(ref<InteropTest::T>(c.result())); \
  }
  DII_ECHO_VAR(echo_record, Record)
  DII_ECHO_VAR(echo_records, RecordSeq)
  DII_ECHO_VAR(echo_value, Value)
  DII_ECHO_VAR(echo_shade, Shade)
  DII_ECHO_VAR(echo_long_seq, LongSeq)
  DII_ECHO_VAR(echo_string_seq, StringSeq)
  DII_ECHO_VAR(echo_octets, OctetSeq)
#undef DII_ECHO_VAR

  InteropTest::LongArray_slice* echo_long_array(const InteropTest::LongArray v) override {
    Call c(this, "echo_long_array");
    put_array<InteropTest::LongArray>(c.in(), InteropTest::_tc_LongArray, v);
    c.returns(InteropTest::_tc_LongArray).invoke();
    InteropTest::LongArray_slice* r = InteropTest::LongArray_alloc();
    take_array<InteropTest::LongArray>(c.result(), InteropTest::_tc_LongArray, r);
    return r;
  }
  InteropTest::Matrix_slice* echo_matrix(const InteropTest::Matrix v) override {
    Call c(this, "echo_matrix");
    put_array<InteropTest::Matrix>(c.in(), InteropTest::_tc_Matrix, v);
    c.returns(InteropTest::_tc_Matrix).invoke();
    InteropTest::Matrix_slice* r = InteropTest::Matrix_alloc();
    take_array<InteropTest::Matrix>(c.result(), InteropTest::_tc_Matrix, r);
    return r;
  }

  CORBA::Long swap(CORBA::Long& a, CORBA::Long& b) override {
    Call c(this, "swap");
    c.inout() <<= a;
    c.inout() <<= b;
    c.returns(CORBA::_tc_long).invoke();
    a = val<CORBA::Long>(c.arg(0));
    b = val<CORBA::Long>(c.arg(1));
    return val<CORBA::Long>(c.result());
  }
  CORBA::Long divide(CORBA::Long a, CORBA::Long b, CORBA::Long& remainder) override {
    Call c(this, "divide");
    c.in() <<= a;
    c.in() <<= b;
    c.out(CORBA::_tc_long).returns(CORBA::_tc_long).raises(InteropTest::_tc_DivideByZero);
    c.invoke(throw_if<InteropTest::DivideByZero>);
    remainder = val<CORBA::Long>(c.arg(2));
    return val<CORBA::Long>(c.result());
  }
  void make(CORBA::Long x, InteropTest::Point& p, InteropTest::Record_out r) override {
    Call c(this, "make");
    c.in() <<= x;
    c.out(InteropTest::_tc_Point).out(InteropTest::_tc_Record).invoke();
    p = ref<InteropTest::Point>(c.arg(1));
    r = new InteropTest::Record(ref<InteropTest::Record>(c.arg(2)));
  }
  void fail(CORBA::Long code, const char* reason) override {
    Call c(this, "fail");
    c.in() <<= code;
    c.in() <<= reason;
    c.raises(InteropTest::_tc_Oops).invoke(throw_if<InteropTest::Oops>);
  }
  void fail_system() override { Call(this, "fail_system").invoke(); }
  CORBA::Long counter() override {
    Call c(this, "_get_counter");
    c.returns(CORBA::_tc_long).invoke();
    return val<CORBA::Long>(c.result());
  }
  void counter(CORBA::Long v) override {
    Call c(this, "_set_counter");
    c.in() <<= v;
    c.invoke();
  }
  char* name() override {
    Call c(this, "_get_name");
    c.returns(CORBA::_tc_string).invoke();
    return CORBA::string_dup(str(c.result()));
  }
  void post(const char* message) override {
    Call c(this, "post");
    c.in() <<= message;
    c.oneway();
  }
  InteropTest::StringSeq* posted() override {
    Call c(this, "posted");
    c.returns(InteropTest::_tc_StringSeq).invoke();
    return new InteropTest::StringSeq(ref<InteropTest::StringSeq>(c.result()));
  }
  InteropTest::Echo_ptr self_ref() override {
    Call c(this, "self_ref");
    c.returns(InteropTest::_tc_Echo).invoke();
    InteropTest::Echo_var e = obj<InteropTest::Echo>(c.result());
    return wrap(e);
  }
  InteropTest::Echo_ptr echo_ref(InteropTest::Echo_ptr other) override {
    Call c(this, "echo_ref");
    c.in() <<= other;
    c.returns(InteropTest::_tc_Echo).invoke();
    InteropTest::Echo_var e = obj<InteropTest::Echo>(c.result());
    return wrap(e);
  }
  CORBA::Boolean is_nil(InteropTest::Echo_ptr other) override {
    Call c(this, "is_nil");
    c.in() <<= other;
    c.returns(CORBA::_tc_boolean).invoke();
    return val<CORBA::Boolean>(c.result());
  }
  char* call_back(InteropTest::Callback_ptr cb, const char* message) override {
    Call c(this, "call_back");
    c.in() <<= cb;
    c.in() <<= message;
    c.returns(CORBA::_tc_string).invoke();
    return CORBA::string_dup(str(c.result()));
  }
  void register_callback(InteropTest::Callback_ptr cb) override {
    Call c(this, "register_callback");
    c.in() <<= cb;
    c.invoke();
  }
  char* trigger(const char* message) override {
    Call c(this, "trigger");
    c.in() <<= message;
    c.returns(CORBA::_tc_string).raises(InteropTest::_tc_Oops);
    c.invoke(throw_if<InteropTest::Oops>);
    return CORBA::string_dup(str(c.result()));
  }
  void shutdown() override { Call(this, "shutdown").oneway(); }
};

// --- the server side --------------------------------------------------------------

// The InteropTest::Echo servant behind the DSI: reads the parameters
// through a CORBA::ServerRequest and calls the static servant impl (not
// activated itself).
class DsiEcho : public PortableServer::DynamicImplementation {
 public:
  DsiEcho(CORBA::ORB_ptr orb, EchoImpl* impl)
      : orb_(CORBA::ORB::_duplicate(orb)), impl_(impl) {}

  char* _primary_interface(const PortableServer::ObjectId&, PortableServer::POA_ptr) override {
    return CORBA::string_dup(InteropTest::Echo::_PD_repoId);
  }

  void invoke(CORBA::ServerRequest_ptr r) override {
    Serve s(orb_, r);
    std::string op = r->operation();
    EchoImpl& e = *impl_;
#define DSI_ECHO(NAME, T, TC)                       \
  if (op == #NAME) {                                \
    s.in(TC).read();                                \
    put(s.result(), e.NAME(val<T>(s.arg(0))));      \
    return s.done();                              \
  }
    DSI_ECHO(echo_boolean, CORBA::Boolean, CORBA::_tc_boolean)
    DSI_ECHO(echo_octet, CORBA::Octet, CORBA::_tc_octet)
    DSI_ECHO(echo_char, CORBA::Char, CORBA::_tc_char)
    DSI_ECHO(echo_wchar, CORBA::WChar, CORBA::_tc_wchar)
    DSI_ECHO(echo_short, CORBA::Short, CORBA::_tc_short)
    DSI_ECHO(echo_ushort, CORBA::UShort, CORBA::_tc_ushort)
    DSI_ECHO(echo_long, CORBA::Long, CORBA::_tc_long)
    DSI_ECHO(echo_ulong, CORBA::ULong, CORBA::_tc_ulong)
    DSI_ECHO(echo_longlong, CORBA::LongLong, CORBA::_tc_longlong)
    DSI_ECHO(echo_ulonglong, CORBA::ULongLong, CORBA::_tc_ulonglong)
    DSI_ECHO(echo_float, CORBA::Float, CORBA::_tc_float)
    DSI_ECHO(echo_double, CORBA::Double, CORBA::_tc_double)
    DSI_ECHO(echo_color, InteropTest::Color, InteropTest::_tc_Color)
#undef DSI_ECHO
    if (op == "echo_string") {
      s.in(CORBA::_tc_string).read();
      CORBA::String_var v = e.echo_string(str(s.arg(0)));
      s.result() <<= v.in();
      return s.done();
    }
    if (op == "echo_wstring") {
      s.in(CORBA::_tc_wstring).read();
      CORBA::WString_var v = e.echo_wstring(wstr(s.arg(0)));
      s.result() <<= v.in();
      return s.done();
    }
    if (op == "echo_point") {
      s.in(InteropTest::_tc_Point).read();
      s.result() <<= e.echo_point(ref<InteropTest::Point>(s.arg(0)));
      return s.done();
    }
#define DSI_ECHO_VAR(NAME, T)                                                       \
  if (op == #NAME) {                                                                \
    s.in(InteropTest::_tc_##T).read();                                              \
    InteropTest::T##_var v = e.NAME(ref<InteropTest::T>(s.arg(0)));                 \
    s.result() <<= v.in();                                                          \
    return s.done();                                                                \
  }
    DSI_ECHO_VAR(echo_record, Record)
    DSI_ECHO_VAR(echo_records, RecordSeq)
    DSI_ECHO_VAR(echo_value, Value)
    DSI_ECHO_VAR(echo_shade, Shade)
    DSI_ECHO_VAR(echo_long_seq, LongSeq)
    DSI_ECHO_VAR(echo_string_seq, StringSeq)
    DSI_ECHO_VAR(echo_octets, OctetSeq)
#undef DSI_ECHO_VAR
    if (op == "echo_long_array") {
      s.in(InteropTest::_tc_LongArray).read();
      InteropTest::LongArray in;
      take_array<InteropTest::LongArray>(s.arg(0), InteropTest::_tc_LongArray, in);
      InteropTest::LongArray_slice* v = e.echo_long_array(in);
      put_array<InteropTest::LongArray>(s.result(), InteropTest::_tc_LongArray, v);
      InteropTest::LongArray_free(v);
      return s.done();
    }
    if (op == "echo_matrix") {
      s.in(InteropTest::_tc_Matrix).read();
      InteropTest::Matrix in;
      take_array<InteropTest::Matrix>(s.arg(0), InteropTest::_tc_Matrix, in);
      InteropTest::Matrix_slice* v = e.echo_matrix(in);
      put_array<InteropTest::Matrix>(s.result(), InteropTest::_tc_Matrix, v);
      InteropTest::Matrix_free(v);
      return s.done();
    }
    if (op == "swap") {
      s.inout(CORBA::_tc_long).inout(CORBA::_tc_long).read();
      CORBA::Long a = val<CORBA::Long>(s.arg(0));
      CORBA::Long b = val<CORBA::Long>(s.arg(1));
      s.result() <<= e.swap(a, b);
      s.arg(0) <<= a;
      s.arg(1) <<= b;
      return s.done();
    }
    if (op == "divide") {
      s.in(CORBA::_tc_long).in(CORBA::_tc_long).out(CORBA::_tc_long).read();
      CORBA::Long rem = 0;
      try {
        s.result() <<= e.divide(val<CORBA::Long>(s.arg(0)), val<CORBA::Long>(s.arg(1)), rem);
      } catch (const InteropTest::DivideByZero& x) {
        return s.raise(x);
      }
      s.arg(2) <<= rem;
      return s.done();
    }
    if (op == "make") {
      s.in(CORBA::_tc_long).out(InteropTest::_tc_Point).out(InteropTest::_tc_Record).read();
      InteropTest::Point p;
      InteropTest::Record_var rec;
      e.make(val<CORBA::Long>(s.arg(0)), p, rec.out());
      s.arg(1) <<= p;
      s.arg(2) <<= rec.in();
      return s.done_void();
    }
    if (op == "fail") {
      s.in(CORBA::_tc_long).in(CORBA::_tc_string).read();
      try {
        e.fail(val<CORBA::Long>(s.arg(0)), str(s.arg(1)));
      } catch (const InteropTest::Oops& x) {
        return s.raise(x);
      }
      return s.done_void();
    }
    if (op == "fail_system") {
      s.read();
      e.fail_system();
      return s.done_void();
    }
    if (op == "_get_counter") {
      s.read();
      s.result() <<= e.counter();
      return s.done();
    }
    if (op == "_set_counter") {
      s.in(CORBA::_tc_long).read();
      e.counter(val<CORBA::Long>(s.arg(0)));
      return s.done_void();
    }
    if (op == "_get_name") {
      s.read();
      CORBA::String_var n = e.name();
      s.result() <<= n.in();
      return s.done();
    }
    if (op == "post") {
      s.in(CORBA::_tc_string).read();
      e.post(str(s.arg(0)));
      return s.done_void();
    }
    if (op == "posted") {
      s.read();
      InteropTest::StringSeq_var v = e.posted();
      s.result() <<= v.in();
      return s.done();
    }
    if (op == "self_ref") {
      s.read();
      InteropTest::Echo_var me = self();
      s.result() <<= me.in();
      return s.done();
    }
    if (op == "echo_ref") {
      s.in(InteropTest::_tc_Echo).read();
      InteropTest::Echo_var other = obj<InteropTest::Echo>(s.arg(0));
      InteropTest::Echo_var res =
          CORBA::is_nil(other) ? self() : InteropTest::Echo::_duplicate(other.in());
      s.result() <<= res.in();
      return s.done();
    }
    if (op == "is_nil") {
      s.in(InteropTest::_tc_Echo).read();
      InteropTest::Echo_var other = obj<InteropTest::Echo>(s.arg(0));
      put(s.result(), e.is_nil(other));
      return s.done();
    }
    if (op == "call_back") {
      s.in(InteropTest::_tc_Callback).in(CORBA::_tc_string).read();
      InteropTest::Callback_var cb = obj<InteropTest::Callback>(s.arg(0));
      CORBA::String_var v = e.call_back(cb, str(s.arg(1)));
      s.result() <<= v.in();
      return s.done();
    }
    if (op == "register_callback") {
      s.in(InteropTest::_tc_Callback).read();
      InteropTest::Callback_var cb = obj<InteropTest::Callback>(s.arg(0));
      e.register_callback(cb);
      return s.done_void();
    }
    if (op == "trigger") {
      s.in(CORBA::_tc_string).read();
      try {
        CORBA::String_var v = e.trigger(str(s.arg(0)));
        s.result() <<= v.in();
      } catch (const InteropTest::Oops& x) {
        return s.raise(x);
      }
      return s.done();
    }
    if (op == "shutdown") {
      s.read();
      e.shutdown();
      return s.done_void();
    }
    throw CORBA::BAD_OPERATION(0, CORBA::COMPLETED_NO);
  }

 private:
  // Reads the parameters of an operation and sets its results through a
  // CORBA::ServerRequest.
  class Serve {
   public:
    Serve(CORBA::ORB_ptr orb, CORBA::ServerRequest_ptr r) : r_(r) {
      orb->create_list(0, params_);
    }
    ~Serve() {
      if (!read_) CORBA::release(params_);
    }
    Serve& in(CORBA::TypeCode_ptr tc) { return add(tc, CORBA::ARG_IN); }
    Serve& inout(CORBA::TypeCode_ptr tc) { return add(tc, CORBA::ARG_INOUT); }
    Serve& out(CORBA::TypeCode_ptr tc) { return add(tc, CORBA::ARG_OUT); }
    // Reads the arguments (the request takes the list).
    Serve& read() {
      read_ = true;
      r_->arguments(params_);
      return *this;
    }
    CORBA::Any& arg(CORBA::ULong i) { return *params_->item(i)->value(); }
    CORBA::Any& result() { return result_; }
    // Ends an operation with a result, or a void one.
    void done() { r_->set_result(result_); }
    void done_void() {}
    template <typename E> void raise(const E& e) {
      CORBA::Any a;
      a <<= e;
      r_->set_exception(a);
    }

   private:
    Serve& add(CORBA::TypeCode_ptr tc, CORBA::Flags flags) {
      params_->add(flags)->value()->replace(tc, nullptr);
      return *this;
    }

    CORBA::ServerRequest_ptr r_;
    CORBA::NVList_ptr params_ = nullptr;
    bool read_ = false;
    CORBA::Any result_;
  };

  // The reference of this servant for the running request.
  InteropTest::Echo_ptr self() {
    CORBA::Object_var o = _this();
    return InteropTest::Echo::_unchecked_narrow(o);
  }

  CORBA::ORB_var orb_;
  PortableServer::Servant_var<EchoImpl> impl_;
};

}  // namespace dii

#endif
