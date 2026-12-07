// rustorb classic C++ mapping: CORBA::TypeCode and CORBA::Any.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_DETAIL_ANY_H
#define RUSTORB_CLASSIC_DETAIL_ANY_H

#include <typeinfo>

namespace CORBA {

enum TCKind {
  tk_null, tk_void, tk_short, tk_long, tk_ushort, tk_ulong, tk_float, tk_double, tk_boolean,
  tk_char, tk_octet, tk_any, tk_TypeCode, tk_Principal, tk_objref, tk_struct, tk_union,
  tk_enum, tk_string, tk_sequence, tk_array, tk_alias, tk_except, tk_longlong, tk_ulonglong,
  tk_longdouble, tk_wchar, tk_wstring, tk_fixed, tk_value, tk_value_box, tk_native,
  tk_abstract_interface, tk_local_interface, tk_component, tk_home, tk_event
};

// A TypeCode: an immutable value of the core, reference counted like an
// object reference.
class TypeCode {
 public:
  class BadKind : public UserException {
   public:
    void _raise() const override { throw *this; }
    const char* _name() const override { return "BadKind"; }
    const char* _rep_id() const override { return "IDL:omg.org/CORBA/TypeCode/BadKind:1.0"; }
  };
  class Bounds : public UserException {
   public:
    void _raise() const override { throw *this; }
    const char* _name() const override { return "Bounds"; }
    const char* _rep_id() const override { return "IDL:omg.org/CORBA/TypeCode/Bounds:1.0"; }
  };

  // Takes tc.
  explicit TypeCode(rorb_typecode* tc) : tc_(tc), count_(1) {}
  ~TypeCode() { rorb_tc_release(tc_); }
  TypeCode(const TypeCode&) = delete;
  TypeCode& operator=(const TypeCode&) = delete;

  static TypeCode_ptr _duplicate(TypeCode_ptr tc) {
    if (tc) tc->count_.fetch_add(1, std::memory_order_relaxed);
    return tc;
  }
  static TypeCode_ptr _nil() { return nullptr; }
  void _rorb_unref() {
    if (count_.fetch_sub(1, std::memory_order_acq_rel) == 1) delete this;
  }

  TCKind kind() const { return static_cast<TCKind>(rorb_tc_kind(tc_)); }
  Boolean equal(TypeCode_ptr o) const { return o && rorb_tc_equal(tc_, o->tc_) != 0; }
  Boolean equivalent(TypeCode_ptr o) const { return o && rorb_tc_equivalent(tc_, o->tc_) != 0; }
  // The strings stay owned by the TypeCode (NUL-terminated copies of the
  // core's).
  const char* id() const { return str(rorb_tc_id, -1); }
  const char* name() const { return str(rorb_tc_name, -2); }
  ULong member_count() const {
    uint32_t n = 0;
    call(rorb_tc_member_count(tc_, &n, &exc_));
    return n;
  }
  const char* member_name(ULong i) const {
    const char* s = nullptr;
    size_t len = 0;
    call(rorb_tc_member_name(tc_, i, &s, &len, &exc_));
    return keep(static_cast<long>(i), s, len);
  }
  TypeCode_ptr member_type(ULong i) const {
    rorb_typecode* t = nullptr;
    call(rorb_tc_member_type(tc_, i, &t, &exc_));
    return new TypeCode(t);
  }
  ULong length() const {
    uint32_t n = 0;
    call(rorb_tc_length(tc_, &n, &exc_));
    return n;
  }
  TypeCode_ptr content_type() const {
    rorb_typecode* t = nullptr;
    call(rorb_tc_content_type(tc_, &t, &exc_));
    return new TypeCode(t);
  }

  rorb_typecode* _rorb_tc() const { return tc_; }

 private:
  const char* str(rorb_status (*f)(const rorb_typecode*, const char**, size_t*,
                                   rorb_exception*),
                  long key) const {
    const char* s = nullptr;
    size_t len = 0;
    call(f(tc_, &s, &len, &exc_));
    return keep(key, s, len);
  }
  const char* keep(long key, const char* s, size_t len) const {
    std::lock_guard<std::mutex> lock(strings_mutex_);
    auto it = strings_.find(key);
    if (it == strings_.end()) it = strings_.emplace(key, std::string(s ? s : "", len)).first;
    return it->second.c_str();
  }
  void call(rorb_status st) const {
    if (st == RORB_LOCAL_EXCEPTION) {
      uint32_t which = exc_.local;
      rorb_exception_clear(&exc_);
      if (which == RORB_TC_BOUNDS) throw Bounds();
      throw BadKind();
    }
    if (st != RORB_OK) {
      rustorb::classic::Exc e;
      std::swap(static_cast<rorb_exception&>(e), exc_);
      rustorb::classic::throw_system(e);
    }
  }

  rorb_typecode* tc_;
  std::atomic<ULong> count_;
  mutable rorb_exception exc_{};
  // id (-1), name (-2) and member names (by index).
  mutable std::mutex strings_mutex_;
  mutable std::map<long, std::string> strings_;
};

inline Boolean is_nil(TypeCode_ptr tc) { return tc == nullptr; }
inline void release(TypeCode_ptr tc) {
  if (tc) tc->_rorb_unref();
}

template <> class ObjVar<TypeCode> {
 public:
  ObjVar() : p_(nullptr) {}
  ObjVar(TypeCode_ptr p) : p_(p) {}
  ObjVar(const ObjVar& o) : p_(TypeCode::_duplicate(o.p_)) {}
  ~ObjVar() { CORBA::release(p_); }
  ObjVar& operator=(TypeCode_ptr p) {
    if (p != p_) {
      CORBA::release(p_);
      p_ = p;
    }
    return *this;
  }
  ObjVar& operator=(const ObjVar& o) {
    if (this != &o) {
      TypeCode_ptr n = TypeCode::_duplicate(o.p_);
      CORBA::release(p_);
      p_ = n;
    }
    return *this;
  }
  TypeCode_ptr operator->() const { return p_; }
  operator TypeCode_ptr&() { return p_; }
  operator TypeCode_ptr() const { return p_; }
  TypeCode_ptr in() const { return p_; }
  TypeCode_ptr& out() {
    CORBA::release(p_);
    p_ = nullptr;
    return p_;
  }
  TypeCode_ptr _retn() {
    TypeCode_ptr r = p_;
    p_ = nullptr;
    return r;
  }

 private:
  TypeCode_ptr p_;
};
typedef ObjVar<TypeCode> TypeCode_var;
typedef ObjOut<TypeCode> TypeCode_out;

// A TypeCode constant (CORBA::_tc_long, the generated _tc_Foo): made the
// first time it is used, never released.
class TypeCodeConst {
 public:
  typedef rorb_typecode* (*Make)();
  constexpr explicit TypeCodeConst(Make make) : make_(make), tc_(nullptr) {}
  TypeCode_ptr get() const {
    TypeCode_ptr t = tc_.load(std::memory_order_acquire);
    if (t) return t;
    TypeCode_ptr n = new TypeCode(make_());
    TypeCode_ptr expected = nullptr;
    if (tc_.compare_exchange_strong(expected, n, std::memory_order_acq_rel)) return n;
    delete n;
    return expected;
  }
  operator TypeCode_ptr() const { return get(); }
  TypeCode_ptr operator->() const { return get(); }

 private:
  Make make_;
  mutable std::atomic<TypeCode_ptr> tc_;
};

}  // namespace CORBA

namespace rustorb {
namespace classic {

inline rorb_typecode* tc_simple(uint32_t kind) {
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_simple(kind, &t, &exc), exc);
  return t;
}
template <uint32_t K> rorb_typecode* make_simple() { return tc_simple(K); }

// A TypeCode of the core as a reference that releases it (for the
// generated TypeCodes, which build on others in one expression).
inline CORBA::TypeCode_var tc_var(rorb_typecode* t) { return new CORBA::TypeCode(t); }

// Helpers for the generated TypeCodes.
inline rorb_typecode* tc_alias(const char* id, const char* name, CORBA::TypeCode_ptr content) {
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_alias(RORB_TK_ALIAS, id, std::strlen(id), name, std::strlen(name),
                      content->_rorb_tc(), &t, &exc),
        exc);
  return t;
}
inline rorb_typecode* tc_interface(const char* id, const char* name) {
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_interface(RORB_TK_OBJREF, id, std::strlen(id), name, std::strlen(name), &t, &exc),
        exc);
  return t;
}
inline rorb_typecode* tc_string(bool wide, CORBA::ULong bound) {
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_string(wide ? 1 : 0, bound, &t, &exc), exc);
  return t;
}
inline rorb_typecode* tc_sequence(CORBA::TypeCode_ptr content, CORBA::ULong bound) {
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_sequence(content->_rorb_tc(), bound, &t, &exc), exc);
  return t;
}
inline rorb_typecode* tc_array(CORBA::TypeCode_ptr content, CORBA::ULong length) {
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_array(content->_rorb_tc(), length, &t, &exc), exc);
  return t;
}
struct Member {
  const char* name;
  CORBA::TypeCode_ptr type;
};
inline rorb_typecode* tc_struct(bool exception, const char* id, const char* name,
                                std::initializer_list<Member> members) {
  std::vector<const char*> names;
  std::vector<size_t> lens;
  std::vector<const rorb_typecode*> types;
  for (const auto& m : members) {
    names.push_back(m.name);
    lens.push_back(std::strlen(m.name));
    types.push_back(m.type->_rorb_tc());
  }
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_struct(exception ? RORB_TK_EXCEPT : RORB_TK_STRUCT, id, std::strlen(id), name,
                       std::strlen(name), names.size(), names.data(), lens.data(), types.data(),
                       &t, &exc),
        exc);
  return t;
}
inline rorb_typecode* tc_enum(const char* id, const char* name,
                              std::initializer_list<const char*> items) {
  std::vector<const char*> names(items);
  std::vector<size_t> lens;
  for (const char* n : names) lens.push_back(std::strlen(n));
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_enum(id, std::strlen(id), name, std::strlen(name), names.size(), names.data(),
                     lens.data(), &t, &exc),
        exc);
  return t;
}
struct UnionMember {
  uint64_t label;
  const char* name;
  CORBA::TypeCode_ptr type;
};
inline rorb_typecode* tc_union(const char* id, const char* name, CORBA::TypeCode_ptr disc,
                               int32_t default_index, std::initializer_list<UnionMember> members) {
  std::vector<uint64_t> labels;
  std::vector<const char*> names;
  std::vector<size_t> lens;
  std::vector<const rorb_typecode*> types;
  for (const auto& m : members) {
    labels.push_back(m.label);
    names.push_back(m.name);
    lens.push_back(std::strlen(m.name));
    types.push_back(m.type->_rorb_tc());
  }
  rorb_typecode* t = nullptr;
  Exc exc;
  check(rorb_tc_union(id, std::strlen(id), name, std::strlen(name), disc->_rorb_tc(),
                      names.size(), labels.data(), default_index, names.data(), lens.data(),
                      types.data(), &t, &exc),
        exc);
  return t;
}

}  // namespace classic
}  // namespace rustorb

namespace CORBA {

inline const TypeCodeConst _tc_null(rustorb::classic::make_simple<RORB_TK_NULL>);
inline const TypeCodeConst _tc_void(rustorb::classic::make_simple<RORB_TK_VOID>);
inline const TypeCodeConst _tc_short(rustorb::classic::make_simple<RORB_TK_SHORT>);
inline const TypeCodeConst _tc_long(rustorb::classic::make_simple<RORB_TK_LONG>);
inline const TypeCodeConst _tc_ushort(rustorb::classic::make_simple<RORB_TK_USHORT>);
inline const TypeCodeConst _tc_ulong(rustorb::classic::make_simple<RORB_TK_ULONG>);
inline const TypeCodeConst _tc_float(rustorb::classic::make_simple<RORB_TK_FLOAT>);
inline const TypeCodeConst _tc_double(rustorb::classic::make_simple<RORB_TK_DOUBLE>);
inline const TypeCodeConst _tc_boolean(rustorb::classic::make_simple<RORB_TK_BOOLEAN>);
inline const TypeCodeConst _tc_char(rustorb::classic::make_simple<RORB_TK_CHAR>);
inline const TypeCodeConst _tc_octet(rustorb::classic::make_simple<RORB_TK_OCTET>);
inline const TypeCodeConst _tc_any(rustorb::classic::make_simple<RORB_TK_ANY>);
inline const TypeCodeConst _tc_TypeCode(rustorb::classic::make_simple<RORB_TK_TYPECODE>);
inline const TypeCodeConst _tc_longlong(rustorb::classic::make_simple<RORB_TK_LONGLONG>);
inline const TypeCodeConst _tc_ulonglong(rustorb::classic::make_simple<RORB_TK_ULONGLONG>);
inline const TypeCodeConst _tc_longdouble(rustorb::classic::make_simple<RORB_TK_LONGDOUBLE>);
inline const TypeCodeConst _tc_wchar(rustorb::classic::make_simple<RORB_TK_WCHAR>);
inline const TypeCodeConst _tc_string(rustorb::classic::make_simple<RORB_TK_STRING>);
inline const TypeCodeConst _tc_wstring(rustorb::classic::make_simple<RORB_TK_WSTRING>);
inline rorb_typecode* _rorb_make_tc_Object() {
  return rustorb::classic::tc_interface("IDL:omg.org/CORBA/Object:1.0", "Object");
}
inline const TypeCodeConst _tc_Object(_rorb_make_tc_Object);

// An any: a TypeCode and a value, both held by the core. Values taken out
// by pointer (strings, structs) stay owned by the any.
class Any {
 public:
  struct from_boolean {
    explicit from_boolean(Boolean v) : val(v) {}
    Boolean val;
  };
  struct from_octet {
    explicit from_octet(Octet v) : val(v) {}
    Octet val;
  };
  struct from_char {
    explicit from_char(Char v) : val(v) {}
    Char val;
  };
  struct from_wchar {
    explicit from_wchar(WChar v) : val(v) {}
    WChar val;
  };
  struct from_string {
    from_string(char* s, ULong b, Boolean nocopy = false) : val(s), bound(b), nc(nocopy) {}
    from_string(const char* s, ULong b) : val(const_cast<char*>(s)), bound(b), nc(false) {}
    char* val;
    ULong bound;
    Boolean nc;
  };
  struct to_boolean {
    explicit to_boolean(Boolean& v) : ref(v) {}
    Boolean& ref;
  };
  struct to_octet {
    explicit to_octet(Octet& v) : ref(v) {}
    Octet& ref;
  };
  struct to_char {
    explicit to_char(Char& v) : ref(v) {}
    Char& ref;
  };
  struct to_wchar {
    explicit to_wchar(WChar& v) : ref(v) {}
    WChar& ref;
  };
  struct to_string {
    to_string(const char*& s, ULong b) : val(s), bound(b) {}
    const char*& val;
    ULong bound;
  };
  struct to_object {
    explicit to_object(Object_ptr& o) : ref(o) {}
    explicit to_object(Object_out o) : ref(o.ptr()) {}
    Object_ptr& ref;
  };

  Any() : a_(rorb_any_new()) {}
  // The type-unsafe constructor of the mapping, for an any of type tc
  // without a value only (value null; the parameters and out arguments of
  // the DII and the DSI): marshalling it or taking a value out of it fails.
  // A value is NO_IMPLEMENT.
  Any(TypeCode_ptr tc, void* value, Boolean release = false) : a_(nullptr) {
    (void)release;
    if (!tc) throw BAD_TYPECODE(0, COMPLETED_NO);
    if (value) throw NO_IMPLEMENT(0, COMPLETED_NO);
    a_ = rorb_any_typed(tc->_rorb_tc());
  }
  Any(const Any& o) : a_(rorb_any_clone(o.a_)) {}
  Any(Any&& o) noexcept : a_(o.a_), held_(std::move(o.held_)) { o.a_ = rorb_any_new(); }
  ~Any() { rorb_any_release(a_); }
  Any& operator=(const Any& o) {
    if (this != &o) {
      rorb_any* n = rorb_any_clone(o.a_);
      rorb_any_release(a_);
      a_ = n;
      held_.reset();
    }
    return *this;
  }

  // As the constructor of the same arguments.
  void replace(TypeCode_ptr tc, void* value, Boolean release = false) {
    Any n(tc, value, release);
    _rorb_set(rorb_any_clone(n.a_));
  }

  TypeCode_ptr type() const { return new TypeCode(rorb_any_type(a_)); }
  void type(TypeCode_ptr tc) {
    rustorb::classic::Exc exc;
    rustorb::classic::check(rorb_any_set_type(a_, tc->_rorb_tc(), &exc), exc);
  }

  // Replaces the value with v of type tc, written by write(out, v).
  template <typename T, typename W>
  void _rorb_insert(TypeCode_ptr tc, const T& v, W write) {
    struct Ctx {
      const T* v;
      W* w;
    } ctx{&v, &write};
    rorb_any* n = nullptr;
    rustorb::classic::Exc exc;
    rorb_status st = rorb_any_insert(
        tc->_rorb_tc(),
        [](void* c, rorb_out* out) -> rorb_status {
          auto* x = static_cast<Ctx*>(c);
          try {
            (*x->w)(out, *x->v);
            return RORB_OK;
          } catch (...) {
            return RORB_CALLBACK_FAILED;
          }
        },
        &ctx, &n, &exc);
    if (st == RORB_CALLBACK_FAILED) throw BAD_PARAM(0, COMPLETED_NO);
    rustorb::classic::check(st, exc);
    rorb_any_release(a_);
    a_ = n;
    held_.reset();
  }
  template <typename T> void _rorb_insert(TypeCode_ptr tc, const T& v) {
    _rorb_insert(tc, v, [](rorb_out* out, const T& x) { rustorb::classic::cdr::write(out, x); });
  }

  // Whether the any holds a value of type tc (aliases ignored).
  Boolean _rorb_is(TypeCode_ptr tc) const {
    rorb_typecode* t = rorb_any_type(a_);
    bool r = rorb_tc_equivalent(t, tc->_rorb_tc()) != 0;
    rorb_tc_release(t);
    return r;
  }
  // Reads the value into v with read(in, v) if it is of type tc.
  template <typename T, typename R> Boolean _rorb_extract(TypeCode_ptr tc, T& v, R read) const {
    if (!_rorb_is(tc)) return false;
    struct Ctx {
      T* v;
      R* r;
    } ctx{&v, &read};
    rustorb::classic::Exc exc;
    rorb_status st = rorb_any_extract(
        a_,
        [](void* c, rorb_in* in) -> rorb_status {
          auto* x = static_cast<Ctx*>(c);
          try {
            (*x->r)(in, *x->v);
            return rorb_in_failed(in) ? RORB_SYSTEM_EXCEPTION : RORB_OK;
          } catch (...) {
            return RORB_CALLBACK_FAILED;
          }
        },
        &ctx, &exc);
    return st == RORB_OK;
  }
  template <typename T> Boolean _rorb_extract(TypeCode_ptr tc, T& v) const {
    return _rorb_extract(tc, v, [](rorb_in* in, T& x) { rustorb::classic::cdr::read(in, x); });
  }
  // Extracts a T owned by the any (for operator>>=(const T*&)).
  template <typename T> Boolean _rorb_extract_ptr(TypeCode_ptr tc, const T*& p) const {
    if (held_ && held_tc_ && rorb_tc_equal(held_tc_.get(), tc->_rorb_tc()) &&
        held_type_ == &typeid(T)) {
      p = static_cast<const T*>(held_.get());
      return true;
    }
    auto v = std::make_shared<T>();
    if (!_rorb_extract(tc, *v)) return false;
    held_ = v;
    held_type_ = &typeid(T);
    held_tc_.reset(rorb_tc_clone(tc->_rorb_tc()), rorb_tc_release);
    p = v.get();
    return true;
  }

  rorb_any* _rorb_any() const { return a_; }
  // Takes n.
  void _rorb_set(rorb_any* n) {
    rorb_any_release(a_);
    a_ = n;
    held_.reset();
  }

 private:
  rorb_any* a_;
  mutable std::shared_ptr<void> held_;
  mutable const std::type_info* held_type_ = nullptr;
  mutable std::shared_ptr<rorb_typecode> held_tc_;
};

typedef VarVar<Any> Any_var;
typedef VarOut<Any> Any_out;

}  // namespace CORBA

namespace rustorb {
namespace classic {
namespace cdr {

template <> struct codec<CORBA::Any> {
  static void write(rorb_out* out, const CORBA::Any& v) { rorb_out_write_any(out, v._rorb_any()); }
  static void read(rorb_in* in, CORBA::Any& v) {
    rorb_any* n = rorb_in_read_any(in);
    if (n) v._rorb_set(n);
  }
};

inline void write_typecode(rorb_out* out, CORBA::TypeCode_ptr tc) {
  if (!tc) throw CORBA::BAD_TYPECODE(0, CORBA::COMPLETED_NO);
  rorb_out_write_typecode(out, tc->_rorb_tc());
}

template <> struct codec<CORBA::TypeCode_var> {
  static void write(rorb_out* out, const CORBA::TypeCode_var& v) {
    rorb_out_write_typecode(out, v.in()->_rorb_tc());
  }
  static void read(rorb_in* in, CORBA::TypeCode_var& v) {
    rorb_typecode* t = rorb_in_read_typecode(in);
    v = t ? new CORBA::TypeCode(t) : nullptr;
  }
};

}  // namespace cdr
}  // namespace classic
}  // namespace rustorb

namespace CORBA {

#define RUSTORB_CLASSIC_ANY_BASIC(TYPE, TC)                                            \
  inline void operator<<=(Any& a, TYPE v) { a._rorb_insert(TC, v); }                    \
  inline Boolean operator>>=(const Any& a, TYPE& v) { return a._rorb_extract(TC, v); }

RUSTORB_CLASSIC_ANY_BASIC(Short, _tc_short)
RUSTORB_CLASSIC_ANY_BASIC(UShort, _tc_ushort)
RUSTORB_CLASSIC_ANY_BASIC(Long, _tc_long)
RUSTORB_CLASSIC_ANY_BASIC(ULong, _tc_ulong)
RUSTORB_CLASSIC_ANY_BASIC(LongLong, _tc_longlong)
RUSTORB_CLASSIC_ANY_BASIC(ULongLong, _tc_ulonglong)
RUSTORB_CLASSIC_ANY_BASIC(Float, _tc_float)
RUSTORB_CLASSIC_ANY_BASIC(Double, _tc_double)
RUSTORB_CLASSIC_ANY_BASIC(LongDouble, _tc_longdouble)
#undef RUSTORB_CLASSIC_ANY_BASIC

inline void operator<<=(Any& a, Any::from_boolean v) { a._rorb_insert(_tc_boolean, v.val); }
inline void operator<<=(Any& a, Any::from_octet v) { a._rorb_insert(_tc_octet, v.val); }
inline void operator<<=(Any& a, Any::from_char v) { a._rorb_insert(_tc_char, v.val); }
inline void operator<<=(Any& a, Any::from_wchar v) { a._rorb_insert(_tc_wchar, v.val); }
inline Boolean operator>>=(const Any& a, Any::to_boolean v) {
  return a._rorb_extract(_tc_boolean, v.ref);
}
inline Boolean operator>>=(const Any& a, Any::to_octet v) {
  return a._rorb_extract(_tc_octet, v.ref);
}
inline Boolean operator>>=(const Any& a, Any::to_char v) {
  return a._rorb_extract(_tc_char, v.ref);
}
inline Boolean operator>>=(const Any& a, Any::to_wchar v) {
  return a._rorb_extract(_tc_wchar, v.ref);
}

inline void operator<<=(Any& a, const char* s) {
  a._rorb_insert(_tc_string, s,
                 [](rorb_out* out, const char* x) { rustorb::classic::cdr::write_string(out, x); });
}
// Takes s.
inline void operator<<=(Any& a, char* s) {
  String_var keep(s);
  a <<= static_cast<const char*>(s);
}
inline void operator<<=(Any& a, Any::from_string s) {
  if (s.bound == 0) {
    a <<= static_cast<const char*>(s.val);
  } else {
    TypeCode_var tc = new TypeCode(rustorb::classic::tc_string(false, s.bound));
    a._rorb_insert(tc.in(), static_cast<const char*>(s.val), [](rorb_out* out, const char* x) {
      rustorb::classic::cdr::write_string(out, x);
    });
  }
  if (s.nc) string_free(s.val);
}
inline Boolean operator>>=(const Any& a, const char*& s) {
  const String_var* p = nullptr;
  if (!a._rorb_extract_ptr(_tc_string, p)) return false;
  s = p->in();
  return true;
}
inline Boolean operator>>=(const Any& a, Any::to_string s) {
  if (s.bound == 0) return a >>= s.val;
  TypeCode_var tc = new TypeCode(rustorb::classic::tc_string(false, s.bound));
  const String_var* p = nullptr;
  if (!a._rorb_extract_ptr(tc.in(), p)) return false;
  s.val = p->in();
  return true;
}
inline void operator<<=(Any& a, const WChar* s) {
  a._rorb_insert(_tc_wstring, s, [](rorb_out* out, const WChar* x) {
    rustorb::classic::cdr::write_wstring(out, x);
  });
}
inline Boolean operator>>=(const Any& a, const WChar*& s) {
  const WString_var* p = nullptr;
  if (!a._rorb_extract_ptr(_tc_wstring, p)) return false;
  s = p->in();
  return true;
}

// An any in an any.
inline void operator<<=(Any& a, const Any& v) {
  a._rorb_insert(_tc_any, v,
                 [](rorb_out* out, const Any& x) { rorb_out_write_any(out, x._rorb_any()); });
}
inline void operator<<=(Any& a, Any* v) {
  a <<= *v;
  delete v;
}
inline Boolean operator>>=(const Any& a, const Any*& v) {
  const Any* p = nullptr;
  if (!a._rorb_extract_ptr<Any>(_tc_any, p)) return false;
  v = p;
  return true;
}

// Object references (of any interface) in an any.
inline void operator<<=(Any& a, Object_ptr v) {
  a._rorb_insert(_tc_Object, v, [](rorb_out* out, Object_ptr x) {
    rorb_out_write_object(out, x ? x->_rorb_handle() : nullptr);
  });
}
inline void operator<<=(Any& a, Object_ptr* v) {
  a <<= *v;
  CORBA::release(*v);
  *v = nullptr;
}
inline Boolean operator>>=(const Any& a, Any::to_object v) {
  rorb_typecode* t = rorb_any_type(a._rorb_any());
  uint32_t kind = rorb_tc_kind(t);
  rorb_tc_release(t);
  if (kind != RORB_TK_OBJREF) return false;
  Object_ptr r = nullptr;
  struct Read {
    void operator()(rorb_in* in, Object_ptr& x) const {
      rorb_object* h = rorb_in_read_object(in);
      x = h ? new Object(h) : nullptr;
    }
  };
  rustorb::classic::Exc exc;
  struct Ctx {
    Object_ptr* r;
  } ctx{&r};
  rorb_status st = rorb_any_extract(
      a._rorb_any(),
      [](void* c, rorb_in* in) -> rorb_status {
        Read()(in, *static_cast<Ctx*>(c)->r);
        return rorb_in_failed(in) ? RORB_SYSTEM_EXCEPTION : RORB_OK;
      },
      &ctx, &exc);
  if (st != RORB_OK) return false;
  v.ref = r;
  return true;
}
inline Boolean operator>>=(const Any& a, Object_ptr& v) { return a >>= Any::to_object(v); }

}  // namespace CORBA

#endif  // RUSTORB_CLASSIC_DETAIL_ANY_H
