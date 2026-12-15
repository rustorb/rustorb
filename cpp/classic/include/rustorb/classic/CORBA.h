// rustorb: the classic CORBA C++ mapping (OMG C++ Language Mapping 1.3),
// on the C ABI of rustorb-ffi. For applications written against that
// mapping, such as OpenRTM-aist (docs/openrtm-cpp.md). It covers what
// those applications use, not the whole mapping. It cannot be used in the
// same translation unit as the IDL to C++11 mapping (<rustorb/corba.h>):
// both define namespace CORBA.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_CORBA_H
#define RUSTORB_CLASSIC_CORBA_H

#include <rustorb/rustorb.h>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <cwchar>
#include <iostream>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#define RUSTORB_CLASSIC 1

namespace CORBA {

// --- basic types ----------------------------------------------------------------

typedef bool Boolean;
typedef char Char;
typedef wchar_t WChar;
typedef unsigned char Octet;
typedef int16_t Short;
typedef uint16_t UShort;
typedef int32_t Long;
typedef uint32_t ULong;
typedef int64_t LongLong;
typedef uint64_t ULongLong;
typedef float Float;
typedef double Double;
typedef long double LongDouble;

typedef Boolean& Boolean_out;
typedef Char& Char_out;
typedef WChar& WChar_out;
typedef Octet& Octet_out;
typedef Short& Short_out;
typedef UShort& UShort_out;
typedef Long& Long_out;
typedef ULong& ULong_out;
typedef LongLong& LongLong_out;
typedef ULongLong& ULongLong_out;
typedef Float& Float_out;
typedef Double& Double_out;
typedef LongDouble& LongDouble_out;

const Boolean TRUE = true;
const Boolean FALSE = false;

// --- strings ----------------------------------------------------------------------

inline char* string_alloc(ULong len) { return new char[len + 1]; }
inline void string_free(char* s) { delete[] s; }
inline char* string_dup(const char* s) {
  if (!s) return nullptr;
  size_t n = std::strlen(s);
  char* r = string_alloc(static_cast<ULong>(n));
  std::memcpy(r, s, n + 1);
  return r;
}
inline WChar* wstring_alloc(ULong len) { return new WChar[len + 1]; }
inline void wstring_free(WChar* s) { delete[] s; }
inline WChar* wstring_dup(const WChar* s) {
  if (!s) return nullptr;
  size_t n = std::wcslen(s);
  WChar* r = wstring_alloc(static_cast<ULong>(n));
  std::memcpy(r, s, (n + 1) * sizeof(WChar));
  return r;
}

typedef char* String_ptr;

class String_out;

// String_var: owns a string from string_alloc / string_dup. Also the type
// of string members of structs and sequences (the mapping's managed
// string type behaves the same).
class String_var {
 public:
  String_var() : p_(nullptr) {}
  String_var(char* p) : p_(p) {}
  String_var(const char* p) : p_(string_dup(p)) {}
  String_var(const String_var& o) : p_(string_dup(o.p_)) {}
  String_var(String_var&& o) noexcept : p_(o.p_) { o.p_ = nullptr; }
  String_var(const std::string& s) : p_(string_dup(s.c_str())) {}
  ~String_var() { string_free(p_); }

  String_var& operator=(char* p) {
    if (p != p_) {
      string_free(p_);
      p_ = p;
    }
    return *this;
  }
  String_var& operator=(const char* p) {
    if (p != p_) {
      char* n = string_dup(p);
      string_free(p_);
      p_ = n;
    }
    return *this;
  }
  String_var& operator=(const String_var& o) {
    if (this != &o) *this = static_cast<const char*>(o.p_);
    return *this;
  }
  String_var& operator=(String_var&& o) noexcept {
    if (this != &o) {
      string_free(p_);
      p_ = o.p_;
      o.p_ = nullptr;
    }
    return *this;
  }
  String_var& operator=(const std::string& s) { return *this = s.c_str(); }

  operator char*&() { return p_; }
  operator const char*() const { return p_; }

  const char* in() const { return p_; }
  char*& inout() { return p_; }
  char*& out() {
    string_free(p_);
    p_ = nullptr;
    return p_;
  }
  char* _retn() {
    char* r = p_;
    p_ = nullptr;
    return r;
  }
  char& operator[](ULong i) { return p_[i]; }
  char operator[](ULong i) const { return p_[i]; }

 private:
  char* p_;
};

inline std::ostream& operator<<(std::ostream& os, const String_var& s) {
  const char* p = s;
  return os << (p ? p : "");
}

class String_out {
 public:
  String_out(char*& p) : p_(p) { p_ = nullptr; }
  String_out(String_var& v) : p_(v.out()) {}
  String_out(const String_out& o) : p_(o.p_) {}
  String_out& operator=(char* p) {
    p_ = p;
    return *this;
  }
  String_out& operator=(const char* p) {
    p_ = string_dup(p);
    return *this;
  }
  String_out& operator=(const String_var& v) {
    p_ = string_dup(v);
    return *this;
  }
  operator char*&() { return p_; }
  char*& ptr() { return p_; }

 private:
  char*& p_;
};

class WString_var {
 public:
  WString_var() : p_(nullptr) {}
  WString_var(WChar* p) : p_(p) {}
  WString_var(const WChar* p) : p_(wstring_dup(p)) {}
  WString_var(const WString_var& o) : p_(wstring_dup(o.p_)) {}
  ~WString_var() { wstring_free(p_); }
  WString_var& operator=(WChar* p) {
    if (p != p_) {
      wstring_free(p_);
      p_ = p;
    }
    return *this;
  }
  WString_var& operator=(const WChar* p) {
    if (p != p_) {
      WChar* n = wstring_dup(p);
      wstring_free(p_);
      p_ = n;
    }
    return *this;
  }
  WString_var& operator=(const WString_var& o) {
    if (this != &o) *this = static_cast<const WChar*>(o.p_);
    return *this;
  }
  operator WChar*&() { return p_; }
  operator const WChar*() const { return p_; }
  const WChar* in() const { return p_; }
  WChar*& inout() { return p_; }
  WChar*& out() {
    wstring_free(p_);
    p_ = nullptr;
    return p_;
  }
  WChar* _retn() {
    WChar* r = p_;
    p_ = nullptr;
    return r;
  }

 private:
  WChar* p_;
};

class WString_out {
 public:
  WString_out(WChar*& p) : p_(p) { p_ = nullptr; }
  WString_out(WString_var& v) : p_(v.out()) {}
  WString_out& operator=(WChar* p) {
    p_ = p;
    return *this;
  }
  WString_out& operator=(const WChar* p) {
    p_ = wstring_dup(p);
    return *this;
  }
  operator WChar*&() { return p_; }
  WChar*& ptr() { return p_; }

 private:
  WChar*& p_;
};

// --- exceptions ---------------------------------------------------------------------

enum CompletionStatus { COMPLETED_YES, COMPLETED_NO, COMPLETED_MAYBE };

class Exception {
 public:
  virtual ~Exception() = default;
  virtual void _raise() const = 0;
  virtual const char* _name() const = 0;
  virtual const char* _rep_id() const = 0;
};

inline std::ostream& operator<<(std::ostream& os, const Exception& e) {
  return os << e._name();
}

class SystemException : public Exception {
 public:
  SystemException() : minor_(0), completed_(COMPLETED_NO) {}
  SystemException(ULong minor, CompletionStatus completed)
      : minor_(minor), completed_(completed) {}
  ULong minor() const { return minor_; }
  void minor(ULong m) { minor_ = m; }
  CompletionStatus completed() const { return completed_; }
  void completed(CompletionStatus c) { completed_ = c; }
  static SystemException* _downcast(Exception* e) { return dynamic_cast<SystemException*>(e); }
  static const SystemException* _downcast(const Exception* e) {
    return dynamic_cast<const SystemException*>(e);
  }

 private:
  ULong minor_;
  CompletionStatus completed_;
};

class UserException : public Exception {
 public:
  static UserException* _downcast(Exception* e) { return dynamic_cast<UserException*>(e); }
  static const UserException* _downcast(const Exception* e) {
    return dynamic_cast<const UserException*>(e);
  }
};

#define RUSTORB_CLASSIC_SYSTEM_EXCEPTION(NAME)                                         \
  class NAME : public SystemException {                                                \
   public:                                                                             \
    NAME() = default;                                                                  \
    NAME(ULong minor, CompletionStatus completed) : SystemException(minor, completed) {} \
    void _raise() const override { throw *this; }                                      \
    const char* _name() const override { return #NAME; }                               \
    const char* _rep_id() const override { return "IDL:omg.org/CORBA/" #NAME ":1.0"; } \
    static NAME* _downcast(Exception* e) { return dynamic_cast<NAME*>(e); }             \
    static const NAME* _downcast(const Exception* e) {                                 \
      return dynamic_cast<const NAME*>(e);                                             \
    }                                                                                  \
  };

#define RUSTORB_CLASSIC_SYSTEM_EXCEPTIONS(X)                                                  \
  X(UNKNOWN) X(BAD_PARAM) X(NO_MEMORY) X(IMP_LIMIT) X(COMM_FAILURE) X(INV_OBJREF)              \
  X(NO_PERMISSION) X(INTERNAL) X(MARSHAL) X(INITIALIZE) X(NO_IMPLEMENT) X(BAD_TYPECODE)         \
  X(BAD_OPERATION) X(NO_RESOURCES) X(NO_RESPONSE) X(PERSIST_STORE) X(BAD_INV_ORDER)            \
  X(TRANSIENT) X(FREE_MEM) X(INV_IDENT) X(INV_FLAG) X(INTF_REPOS) X(BAD_CONTEXT)               \
  X(OBJ_ADAPTER) X(DATA_CONVERSION) X(OBJECT_NOT_EXIST) X(TRANSACTION_REQUIRED)                \
  X(TRANSACTION_ROLLEDBACK) X(INVALID_TRANSACTION) X(INV_POLICY) X(CODESET_INCOMPATIBLE)       \
  X(REBIND) X(TIMEOUT) X(TRANSACTION_UNAVAILABLE) X(TRANSACTION_MODE) X(BAD_QOS)               \
  X(INVALID_ACTIVITY) X(ACTIVITY_COMPLETED) X(ACTIVITY_REQUIRED)

RUSTORB_CLASSIC_SYSTEM_EXCEPTIONS(RUSTORB_CLASSIC_SYSTEM_EXCEPTION)

class Any;

}  // namespace CORBA

// --- helpers of the runtime and the generated code ---------------------------------

namespace rustorb {
namespace classic {

struct Exc : rorb_exception {
  Exc() : rorb_exception{} {}
  ~Exc() { rorb_exception_clear(this); }
  Exc(const Exc&) = delete;
  Exc& operator=(const Exc&) = delete;
};

// A new system exception of the name NAME of CORBA::NAME (UNKNOWN for
// a name that is not one).
inline CORBA::SystemException* make_system(const std::string& name, CORBA::ULong minor,
                                           CORBA::CompletionStatus completed) {
#define RUSTORB_CLASSIC_MAKE_IF(NAME) \
  if (name == #NAME) return new CORBA::NAME(minor, completed);
  RUSTORB_CLASSIC_SYSTEM_EXCEPTIONS(RUSTORB_CLASSIC_MAKE_IF)
#undef RUSTORB_CLASSIC_MAKE_IF
  return new CORBA::UNKNOWN(minor, completed);
}

// A new system exception of what exc describes.
inline CORBA::SystemException* make_system(const rorb_exception& exc) {
  std::string id(exc.repository_id ? exc.repository_id : "", exc.repository_id_len);
  const std::string prefix = "IDL:omg.org/CORBA/";
  std::string name;
  if (id.compare(0, prefix.size(), prefix) == 0) {
    name = id.substr(prefix.size(), id.rfind(':') - prefix.size());
  }
  return make_system(name, exc.minor, static_cast<CORBA::CompletionStatus>(exc.completed));
}

// Throws the system exception exc describes.
[[noreturn]] inline void throw_system(const rorb_exception& exc) {
  std::string id(exc.repository_id ? exc.repository_id : "", exc.repository_id_len);
  const std::string prefix = "IDL:omg.org/CORBA/";
  CORBA::ULong minor = exc.minor;
  CORBA::CompletionStatus completed = static_cast<CORBA::CompletionStatus>(exc.completed);
  if (id.compare(0, prefix.size(), prefix) == 0) {
    std::string name = id.substr(prefix.size(), id.rfind(':') - prefix.size());
#define RUSTORB_CLASSIC_THROW_IF(NAME) \
  if (name == #NAME) throw CORBA::NAME(minor, completed);
    RUSTORB_CLASSIC_SYSTEM_EXCEPTIONS(RUSTORB_CLASSIC_THROW_IF)
#undef RUSTORB_CLASSIC_THROW_IF
  }
  throw CORBA::UNKNOWN(minor, completed);
}

// Local exceptions of the C ABI are thrown by local_thrower, which the
// PortableServer part sets (it knows their C++ types).
using LocalThrower = void (*)(const rorb_exception& exc);
inline LocalThrower& local_thrower() {
  static LocalThrower t = nullptr;
  return t;
}

inline void check(rorb_status status, const rorb_exception& exc) {
  if (status == RORB_OK) return;
  if (status == RORB_SYSTEM_EXCEPTION) throw_system(exc);
  if (status == RORB_LOCAL_EXCEPTION && local_thrower()) local_thrower()(exc);
  throw CORBA::UNKNOWN(0, CORBA::COMPLETED_MAYBE);
}

// Throws MARSHAL if the stream failed.
inline void check_in(rorb_in* in) {
  if (rorb_in_failed(in)) {
    Exc exc;
    rorb_in_error(in, &exc);
    throw_system(exc);
  }
}

}  // namespace classic
}  // namespace rustorb

namespace CORBA {

// --- object references -------------------------------------------------------------

class Object;
typedef Object* Object_ptr;
class Context;
typedef Context* Context_ptr;
class ContextList;
typedef ContextList* ContextList_ptr;
class NVList;
typedef NVList* NVList_ptr;
class NamedValue;
typedef NamedValue* NamedValue_ptr;
class ExceptionList;
typedef ExceptionList* ExceptionList_ptr;
class Request;
typedef Request* Request_ptr;
template <typename T> class ObjOut;
typedef ObjOut<Request> Request_out;
// The flags of DII arguments and requests (detail/dii.h).
typedef ULong Flags;
class ORB;
typedef ORB* ORB_ptr;
class TypeCode;
typedef TypeCode* TypeCode_ptr;
class Policy;
typedef Policy* Policy_ptr;
// The Interface Repository: the classes are in the stubs generated from
// InterfaceRepository.idl of rustorb-idl (docs/interface-repository.md),
// which Object::_get_interface and ORB::create_operation_list need.
class InterfaceDef;
class OperationDef;

// The base of object references. A reference is reference counted: nil is
// the null pointer, _duplicate adds a reference and release drops one.
// References to remote objects hold a handle of the core; local objects
// (the ORB, POAs, policies) have none.
class Object {
 public:
  static Object_ptr _duplicate(Object_ptr obj) {
    if (obj) obj->_rorb_ref();
    return obj;
  }
  static Object_ptr _narrow(Object_ptr obj) { return _duplicate(obj); }
  static Object_ptr _nil() { return nullptr; }
  // A reference to the object of h (taken).
  static Object_ptr _rorb_from_handle(rorb_object* h) { return h ? new Object(h) : nullptr; }
  static constexpr const char* _PD_repoId = "IDL:omg.org/CORBA/Object:1.0";
  static constexpr const char* _rorb_repository_id = "IDL:omg.org/CORBA/Object:1.0";

  // A reference to the object of the core handle h (taken).
  explicit Object(rorb_object* h) : handle_(h), count_(1) {}
  virtual ~Object() { rorb_object_release(handle_); }
  Object(const Object&) = delete;
  Object& operator=(const Object&) = delete;

  Boolean _is_a(const char* repository_id);
  Boolean _non_existent();
  Boolean _is_equivalent(Object_ptr other);
  ULong _hash(ULong maximum);
  // Whether this is a local object (no core handle).
  virtual Boolean _is_local() const { return handle_ == nullptr; }
  // Sends _interface: the target's InterfaceDef in its Interface
  // Repository (the server raises INTF_REPOS when it has none). T is
  // CORBA::InterfaceDef, from the stubs generated from
  // InterfaceRepository.idl: include them where it is called. Local
  // objects raise NO_IMPLEMENT.
  template <typename T = InterfaceDef> T* _get_interface();

  // The DII (detail/dii.h).
  Request_ptr _request(const char* operation);
  void _create_request(Context_ptr ctx, const char* operation, NVList_ptr arg_list,
                       NamedValue_ptr result, Request_out request, Flags req_flags);
  void _create_request(Context_ptr ctx, const char* operation, NVList_ptr arg_list,
                       NamedValue_ptr result, ExceptionList_ptr exclist,
                       ContextList_ptr ctxlist, Request_out request, Flags req_flags);

  rorb_object* _rorb_handle() const { return handle_; }
  // A new core handle of the same object, or null.
  rorb_object* _rorb_clone_handle() const { return handle_ ? rorb_object_clone(handle_) : nullptr; }

  void _rorb_ref() { count_.fetch_add(1, std::memory_order_relaxed); }
  void _rorb_unref() {
    if (count_.fetch_sub(1, std::memory_order_acq_rel) == 1) delete this;
  }

 protected:
  Object() : handle_(nullptr), count_(1) {}

 private:
  rorb_object* handle_;
  std::atomic<ULong> count_;
};

inline Boolean is_nil(Object_ptr obj) { return obj == nullptr; }
inline void release(Object_ptr obj) {
  if (obj) obj->_rorb_unref();
}

// T_var of an interface T: owns one reference.
template <typename T> class ObjVar {
 public:
  typedef T* ptr_type;
  ObjVar() : p_(nullptr) {}
  ObjVar(T* p) : p_(p) {}
  ObjVar(const ObjVar& o) : p_(o.p_ ? T::_duplicate(o.p_) : nullptr) {}
  ObjVar(ObjVar&& o) noexcept : p_(o.p_) { o.p_ = nullptr; }
  ~ObjVar() { CORBA::release(p_); }
  ObjVar& operator=(T* p) {
    if (p != p_) {
      CORBA::release(p_);
      p_ = p;
    }
    return *this;
  }
  ObjVar& operator=(const ObjVar& o) {
    if (this != &o) {
      T* n = o.p_ ? T::_duplicate(o.p_) : nullptr;
      CORBA::release(p_);
      p_ = n;
    }
    return *this;
  }
  ObjVar& operator=(ObjVar&& o) noexcept {
    if (this != &o) {
      CORBA::release(p_);
      p_ = o.p_;
      o.p_ = nullptr;
    }
    return *this;
  }
  T* operator->() const { return p_; }
  operator T*&() { return p_; }
  // A reference, so that a const T_var also binds to a "const T_ptr&"
  // parameter (OpenRTM-aist's sequence functors take one).
  operator T* const&() const { return p_; }
  T* in() const { return p_; }
  T*& inout() { return p_; }
  T*& out() {
    CORBA::release(p_);
    p_ = nullptr;
    return p_;
  }
  T* _retn() {
    T* r = p_;
    p_ = nullptr;
    return r;
  }
  T* ptr() const { return p_; }

 private:
  T* p_;
};

template <typename T> class ObjOut {
 public:
  ObjOut(T*& p) : p_(p) { p_ = nullptr; }
  ObjOut(ObjVar<T>& v) : p_(v.out()) {}
  ObjOut(const ObjOut& o) : p_(o.p_) {}
  ObjOut& operator=(T* p) {
    p_ = p;
    return *this;
  }
  ObjOut& operator=(const ObjVar<T>& v) {
    p_ = v.in() ? T::_duplicate(v.in()) : nullptr;
    return *this;
  }
  operator T*&() { return p_; }
  T*& ptr() { return p_; }
  T* operator->() { return p_; }

 private:
  T*& p_;
};

typedef ObjVar<Object> Object_var;
typedef ObjOut<Object> Object_out;

// --- sequences ---------------------------------------------------------------------

// An unbounded sequence of T. The elements live in a buffer from allocbuf;
// String_var and ObjVar elements manage what they hold.
template <typename T> class Sequence {
 public:
  typedef T value_type;
  static T* allocbuf(ULong n) { return n ? new T[n] : nullptr; }
  static void freebuf(T* b) { delete[] b; }

  Sequence() : max_(0), len_(0), buf_(nullptr), release_(true) {}
  explicit Sequence(ULong max) : max_(max), len_(0), buf_(allocbuf(max)), release_(true) {}
  Sequence(ULong max, ULong len, T* data, Boolean release = false)
      : max_(max), len_(len), buf_(data), release_(release) {}
  Sequence(const Sequence& o) : max_(o.len_), len_(o.len_), buf_(allocbuf(o.len_)), release_(true) {
    for (ULong i = 0; i < len_; ++i) buf_[i] = o.buf_[i];
  }
  Sequence(Sequence&& o) noexcept
      : max_(o.max_), len_(o.len_), buf_(o.buf_), release_(o.release_) {
    o.max_ = o.len_ = 0;
    o.buf_ = nullptr;
    o.release_ = true;
  }
  virtual ~Sequence() {
    if (release_) freebuf(buf_);
  }
  Sequence& operator=(const Sequence& o) {
    if (this == &o) return *this;
    if (max_ < o.len_) {
      T* b = allocbuf(o.len_);
      if (release_) freebuf(buf_);
      buf_ = b;
      max_ = o.len_;
      release_ = true;
    }
    for (ULong i = 0; i < o.len_; ++i) buf_[i] = o.buf_[i];
    for (ULong i = o.len_; i < len_; ++i) buf_[i] = T();
    len_ = o.len_;
    return *this;
  }
  Sequence& operator=(Sequence&& o) noexcept {
    if (this != &o) {
      if (release_) freebuf(buf_);
      max_ = o.max_;
      len_ = o.len_;
      buf_ = o.buf_;
      release_ = o.release_;
      o.max_ = o.len_ = 0;
      o.buf_ = nullptr;
      o.release_ = true;
    }
    return *this;
  }

  ULong maximum() const { return max_; }
  ULong length() const { return len_; }
  void length(ULong n) {
    if (n > max_) {
      T* b = allocbuf(n);
      for (ULong i = 0; i < len_; ++i) b[i] = std::move(buf_[i]);
      if (release_) freebuf(buf_);
      buf_ = b;
      max_ = n;
      release_ = true;
    } else {
      // i < max_ always holds (len_ <= max_); it tells GCC so, whose
      // -Wstringop-overflow otherwise warns at -O2.
      for (ULong i = n; i < len_ && i < max_; ++i) buf_[i] = T();
    }
    len_ = n;
  }
  T& operator[](ULong i) { return buf_[i]; }
  const T& operator[](ULong i) const { return buf_[i]; }
  Boolean release() const { return release_; }
  void replace(ULong max, ULong len, T* data, Boolean release = false) {
    if (release_) freebuf(buf_);
    max_ = max;
    len_ = len;
    buf_ = data;
    release_ = release;
  }
  const T* get_buffer() const { return buf_; }
  T* get_buffer(Boolean orphan = false) {
    if (!buf_ && !orphan) {
      buf_ = allocbuf(max_);
      release_ = true;
    }
    if (!orphan) return buf_;
    if (!release_) return nullptr;
    T* r = buf_;
    max_ = len_ = 0;
    buf_ = nullptr;
    release_ = true;
    return r;
  }

 private:
  ULong max_;
  ULong len_;
  T* buf_;
  Boolean release_;
};

// A bounded sequence: maximum is N, and length past it is BAD_PARAM.
template <typename T, ULong N> class BoundedSequence : public Sequence<T> {
 public:
  BoundedSequence() : Sequence<T>(N) {}
  BoundedSequence(ULong len, T* data, Boolean release = false)
      : Sequence<T>(N, len, data, release) {}
  ULong length() const { return Sequence<T>::length(); }
  void length(ULong n) {
    if (n > N) throw BAD_PARAM(0, COMPLETED_NO);
    Sequence<T>::length(n);
  }
};

// T_var of a type of variable length (and of sequences): owns a T*.
template <typename T> class VarVar {
 public:
  VarVar() : p_(nullptr) {}
  VarVar(T* p) : p_(p) {}
  VarVar(const VarVar& o) : p_(o.p_ ? new T(*o.p_) : nullptr) {}
  VarVar(VarVar&& o) noexcept : p_(o.p_) { o.p_ = nullptr; }
  ~VarVar() { delete p_; }
  VarVar& operator=(T* p) {
    if (p != p_) {
      delete p_;
      p_ = p;
    }
    return *this;
  }
  VarVar& operator=(const VarVar& o) {
    if (this != &o) {
      T* n = o.p_ ? new T(*o.p_) : nullptr;
      delete p_;
      p_ = n;
    }
    return *this;
  }
  VarVar& operator=(VarVar&& o) noexcept {
    if (this != &o) {
      delete p_;
      p_ = o.p_;
      o.p_ = nullptr;
    }
    return *this;
  }
  T* operator->() { return p_; }
  const T* operator->() const { return p_; }
  T& operator*() { return *p_; }
  const T& operator*() const { return *p_; }
  operator T&() { return *p_; }
  operator const T&() const { return *p_; }
  operator T*&() { return p_; }
  const T& in() const { return *p_; }
  T& inout() { return *p_; }
  T*& out() {
    delete p_;
    p_ = nullptr;
    return p_;
  }
  T* _retn() {
    T* r = p_;
    p_ = nullptr;
    return r;
  }
  T* ptr() const { return p_; }

 private:
  T* p_;
};

// The _var of a sequence also has operator[].
template <typename T> class SeqVar : public VarVar<T> {
 public:
  using VarVar<T>::VarVar;
  using VarVar<T>::operator=;
  SeqVar() = default;
  auto& operator[](ULong i) { return (*this->ptr())[i]; }
  const auto& operator[](ULong i) const { return (*this->ptr())[i]; }
};

template <typename T> class VarOut {
 public:
  VarOut(T*& p) : p_(p) { p_ = nullptr; }
  VarOut(VarVar<T>& v) : p_(v.out()) {}
  VarOut(const VarOut& o) : p_(o.p_) {}
  VarOut& operator=(T* p) {
    p_ = p;
    return *this;
  }
  operator T*&() { return p_; }
  T*& ptr() { return p_; }
  T* operator->() { return p_; }

 private:
  T*& p_;
};

template <typename T> class SeqOut : public VarOut<T> {
 public:
  using VarOut<T>::VarOut;
  using VarOut<T>::operator=;
  SeqOut(SeqVar<T>& v) : VarOut<T>(v.out()) {}
  auto& operator[](ULong i) { return (*this->ptr())[i]; }
};

// T_var of a type of fixed length: holds a T.
template <typename T> class FixVar {
 public:
  FixVar() : p_(nullptr) {}
  FixVar(T* p) : p_(p) {}
  FixVar(const T& v) : p_(new T(v)) {}
  FixVar(const FixVar& o) : p_(o.p_ ? new T(*o.p_) : nullptr) {}
  ~FixVar() { delete p_; }
  FixVar& operator=(T* p) {
    if (p != p_) {
      delete p_;
      p_ = p;
    }
    return *this;
  }
  FixVar& operator=(const T& v) {
    if (p_) {
      *p_ = v;
    } else {
      p_ = new T(v);
    }
    return *this;
  }
  FixVar& operator=(const FixVar& o) {
    if (this != &o) {
      T* n = o.p_ ? new T(*o.p_) : nullptr;
      delete p_;
      p_ = n;
    }
    return *this;
  }
  T* operator->() { return p_; }
  const T* operator->() const { return p_; }
  operator T&() { return *p_; }
  operator const T&() const { return *p_; }
  const T& in() const { return *p_; }
  T& inout() { return *p_; }
  T& out() {
    if (!p_) p_ = new T();
    return *p_;
  }
  T _retn() { return *p_; }

 private:
  T* p_;
};

typedef Sequence<Octet> OctetSeq;
typedef SeqVar<OctetSeq> OctetSeq_var;
typedef Sequence<String_var> StringSeq;
typedef SeqVar<StringSeq> StringSeq_var;

}  // namespace CORBA

#include <rustorb/classic/detail/cdr.h>
#include <rustorb/classic/detail/any.h>
#include <rustorb/classic/detail/orb.h>
#include <rustorb/classic/PortableServer.h>
#include <rustorb/classic/detail/stub.h>
#include <rustorb/classic/detail/dii.h>

#endif  // RUSTORB_CLASSIC_CORBA_H
