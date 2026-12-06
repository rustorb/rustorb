// rustorb classic C++ mapping: marshalling of values (codec<T>), used by
// the generated code, anys and CdrMemoryStream. Not an application API
// except CdrMemoryStream.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORB_CLASSIC_DETAIL_CDR_H
#define RUSTORB_CLASSIC_DETAIL_CDR_H

namespace rustorb {
namespace classic {

// Version of the contract between the generated code and these headers.
constexpr int generated_code_version = 1;

namespace cdr {

// codec<T>::write(rorb_out*, const T&) and codec<T>::read(rorb_in*, T&).
// The generated code specialises it for its structs, unions, enums,
// exceptions and interfaces.
template <typename T, typename Enable = void> struct codec;

template <typename T> struct prim_kind : std::integral_constant<int, -1> {};
template <> struct prim_kind<CORBA::Octet> : std::integral_constant<int, RORB_PRIM_OCTET> {};
template <> struct prim_kind<CORBA::Char> : std::integral_constant<int, RORB_PRIM_OCTET> {};
template <> struct prim_kind<CORBA::Short> : std::integral_constant<int, RORB_PRIM_SHORT> {};
template <> struct prim_kind<CORBA::UShort> : std::integral_constant<int, RORB_PRIM_USHORT> {};
template <> struct prim_kind<CORBA::Long> : std::integral_constant<int, RORB_PRIM_LONG> {};
template <> struct prim_kind<CORBA::ULong> : std::integral_constant<int, RORB_PRIM_ULONG> {};
template <> struct prim_kind<CORBA::LongLong> : std::integral_constant<int, RORB_PRIM_LONGLONG> {};
template <> struct prim_kind<CORBA::ULongLong>
    : std::integral_constant<int, RORB_PRIM_ULONGLONG> {};
template <> struct prim_kind<CORBA::Float> : std::integral_constant<int, RORB_PRIM_FLOAT> {};
template <> struct prim_kind<CORBA::Double> : std::integral_constant<int, RORB_PRIM_DOUBLE> {};

#define RUSTORB_CLASSIC_PRIMITIVE_CODEC(TYPE, WRITE, READ, CAST)                    \
  template <> struct codec<TYPE> {                                                  \
    static void write(rorb_out* out, TYPE v) { WRITE(out, static_cast<CAST>(v)); } \
    static void read(rorb_in* in, TYPE& v) { v = static_cast<TYPE>(READ(in)); }     \
  };

RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::Octet, rorb_out_write_octet, rorb_in_read_octet, uint8_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::Char, rorb_out_write_char, rorb_in_read_char, char)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::Short, rorb_out_write_short, rorb_in_read_short, int16_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::UShort, rorb_out_write_ushort, rorb_in_read_ushort,
                                uint16_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::Long, rorb_out_write_long, rorb_in_read_long, int32_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::ULong, rorb_out_write_ulong, rorb_in_read_ulong, uint32_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::LongLong, rorb_out_write_longlong, rorb_in_read_longlong,
                                int64_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::ULongLong, rorb_out_write_ulonglong,
                                rorb_in_read_ulonglong, uint64_t)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::Float, rorb_out_write_float, rorb_in_read_float, float)
RUSTORB_CLASSIC_PRIMITIVE_CODEC(CORBA::Double, rorb_out_write_double, rorb_in_read_double,
                                double)
#undef RUSTORB_CLASSIC_PRIMITIVE_CODEC

template <> struct codec<CORBA::Boolean> {
  static void write(rorb_out* out, CORBA::Boolean v) { rorb_out_write_boolean(out, v ? 1 : 0); }
  static void read(rorb_in* in, CORBA::Boolean& v) { v = rorb_in_read_boolean(in) != 0; }
};

template <> struct codec<CORBA::WChar> {
  static void write(rorb_out* out, CORBA::WChar v) {
    rorb_out_write_wchar(out, static_cast<uint16_t>(v));
  }
  static void read(rorb_in* in, CORBA::WChar& v) {
    v = static_cast<CORBA::WChar>(rorb_in_read_wchar(in));
  }
};

template <> struct codec<CORBA::LongDouble> {
  static void write(rorb_out* out, CORBA::LongDouble v) {
    uint64_t hi, lo;
    rorb_longdouble_from_double(static_cast<double>(v), &hi, &lo);
    rorb_out_write_longdouble(out, hi, lo);
  }
  static void read(rorb_in* in, CORBA::LongDouble& v) {
    uint64_t hi = 0, lo = 0;
    rorb_in_read_longdouble(in, &hi, &lo);
    v = rorb_longdouble_to_double(hi, lo);
  }
};

// Strings are UTF-8 on the C ABI; the classic mapping's strings are bytes
// that the application gives in its own encoding, passed through as they
// are.
inline void write_string(rorb_out* out, const char* s) {
  rorb_out_write_string(out, s ? s : "", s ? std::strlen(s) : 0);
}
inline char* read_string(rorb_in* in) {
  size_t len = 0;
  const char* s = rorb_in_read_string(in, &len);
  char* r = CORBA::string_alloc(static_cast<CORBA::ULong>(len));
  if (s && len) std::memcpy(r, s, len);
  r[len] = 0;
  return r;
}

template <> struct codec<CORBA::String_var> {
  static void write(rorb_out* out, const CORBA::String_var& v) { write_string(out, v.in()); }
  static void read(rorb_in* in, CORBA::String_var& v) { v = read_string(in); }
};

// wchar_t is UTF-32 (or UTF-16 on Windows); the ABI takes UTF-16.
inline void write_wstring(rorb_out* out, const CORBA::WChar* s) {
  std::vector<uint16_t> u;
  if (s) {
    for (; *s; ++s) {
      uint32_t c = static_cast<uint32_t>(*s);
      if (sizeof(CORBA::WChar) > 2 && c > 0xFFFF) {
        c -= 0x10000;
        u.push_back(static_cast<uint16_t>(0xD800 + (c >> 10)));
        u.push_back(static_cast<uint16_t>(0xDC00 + (c & 0x3FF)));
      } else {
        u.push_back(static_cast<uint16_t>(c));
      }
    }
  }
  rorb_out_write_wstring(out, u.data(), u.size());
}
inline CORBA::WChar* read_wstring(rorb_in* in) {
  size_t len = 0;
  const uint16_t* s = rorb_in_read_wstring(in, &len);
  std::vector<CORBA::WChar> w;
  for (size_t i = 0; s && i < len; ++i) {
    uint32_t c = s[i];
    if (sizeof(CORBA::WChar) > 2 && c >= 0xD800 && c < 0xDC00 && i + 1 < len) {
      c = 0x10000 + ((c - 0xD800) << 10) + (s[i + 1] - 0xDC00);
      ++i;
    }
    w.push_back(static_cast<CORBA::WChar>(c));
  }
  CORBA::WChar* r = CORBA::wstring_alloc(static_cast<CORBA::ULong>(w.size()));
  if (!w.empty()) std::memcpy(r, w.data(), w.size() * sizeof(CORBA::WChar));
  r[w.size()] = 0;
  return r;
}

template <> struct codec<CORBA::WString_var> {
  static void write(rorb_out* out, const CORBA::WString_var& v) { write_wstring(out, v.in()); }
  static void read(rorb_in* in, CORBA::WString_var& v) { v = read_wstring(in); }
};

// Object references: interfaces provide T::_rorb_from_handle.
template <typename T> struct codec<CORBA::ObjVar<T>> {
  static void write(rorb_out* out, const CORBA::ObjVar<T>& v) {
    rorb_out_write_object(out, v.in() ? v.in()->_rorb_handle() : nullptr);
  }
  static void read(rorb_in* in, CORBA::ObjVar<T>& v) {
    rorb_object* h = rorb_in_read_object(in);
    v = h ? T::_rorb_from_handle(h) : nullptr;
  }
};

inline size_t min_size(int kind) {
  switch (kind) {
    case RORB_PRIM_SHORT:
    case RORB_PRIM_USHORT:
      return 2;
    case RORB_PRIM_LONG:
    case RORB_PRIM_ULONG:
    case RORB_PRIM_FLOAT:
      return 4;
    case RORB_PRIM_LONGLONG:
    case RORB_PRIM_ULONGLONG:
    case RORB_PRIM_DOUBLE:
      return 8;
    default:
      return 1;
  }
}

template <typename T> struct codec<CORBA::Sequence<T>> {
  static void write(rorb_out* out, const CORBA::Sequence<T>& v) {
    CORBA::ULong n = v.length();
    rorb_out_write_ulong(out, n);
    if constexpr (prim_kind<T>::value >= 0) {
      rorb_out_write_array(out, prim_kind<T>::value, v.get_buffer(), n);
    } else {
      for (CORBA::ULong i = 0; i < n; ++i) codec<T>::write(out, v[i]);
    }
  }
  static void read(rorb_in* in, CORBA::Sequence<T>& v) {
    constexpr int kind = prim_kind<T>::value;
    CORBA::ULong n = rorb_in_read_length(in, kind >= 0 ? min_size(kind) : 1);
    if (rorb_in_failed(in)) return;
    v.length(n);
    if constexpr (kind >= 0) {
      rorb_in_read_array(in, kind, v.get_buffer(), n);
    } else {
      for (CORBA::ULong i = 0; i < n && !rorb_in_failed(in); ++i) codec<T>::read(in, v[i]);
    }
  }
};

template <typename T, CORBA::ULong N> struct codec<CORBA::BoundedSequence<T, N>> {
  static void write(rorb_out* out, const CORBA::BoundedSequence<T, N>& v) {
    codec<CORBA::Sequence<T>>::write(out, v);
  }
  static void read(rorb_in* in, CORBA::BoundedSequence<T, N>& v) {
    CORBA::Sequence<T> s;
    codec<CORBA::Sequence<T>>::read(in, s);
    if (s.length() > N) {
      rorb_in_fail(in);
      return;
    }
    v.length(s.length());
    for (CORBA::ULong i = 0; i < s.length(); ++i) v[i] = s[i];
  }
};

// An array T[N] (one dimension; the generator nests them).
template <typename T, size_t N> struct codec<T[N]> {
  static void write(rorb_out* out, const T (&v)[N]) {
    for (size_t i = 0; i < N; ++i) codec<T>::write(out, v[i]);
  }
  static void read(rorb_in* in, T (&v)[N]) {
    for (size_t i = 0; i < N; ++i) codec<T>::read(in, v[i]);
  }
};

}  // namespace cdr

// T_copy of the generated arrays: copies an element (itself an array for
// arrays of more than one dimension).
template <typename T> void copy_element(T& to, const T& from) { to = from; }
template <typename T, size_t N> void copy_element(T (&to)[N], const T (&from)[N]) {
  for (size_t i = 0; i < N; ++i) copy_element(to[i], from[i]);
}

namespace cdr {

// Enums go as their position, an unsigned long.
template <typename T> struct codec<T, std::enable_if_t<std::is_enum<T>::value>> {
  static void write(rorb_out* out, T v) { rorb_out_write_ulong(out, static_cast<uint32_t>(v)); }
  static void read(rorb_in* in, T& v) { v = static_cast<T>(rorb_in_read_ulong(in)); }
};

// An object reference (nil for a local object).
inline void write_object(rorb_out* out, CORBA::Object_ptr o) {
  rorb_out_write_object(out, o ? o->_rorb_handle() : nullptr);
}

template <typename T> void write(rorb_out* out, const T& v) { codec<T>::write(out, v); }
template <typename T> void read(rorb_in* in, T& v) { codec<T>::read(in, v); }

}  // namespace cdr

// Values as CDR bytes outside a call, as data ports send them
// (docs/openrtm-cpp.md): plain CDR from offset 0 in the chosen byte order.
class CdrMemoryStream {
 public:
  CdrMemoryStream() : little_endian_(is_little_endian()) {}
  // The byte order of what encode writes and decode reads.
  void little_endian(bool v) { little_endian_ = v; }
  bool little_endian() const { return little_endian_; }

  template <typename T> void encode(const T& value) {
    Exc exc;
    rorb_bytes b{};
    rorb_status st = rorb_cdr_encode(
        [](void* ctx, rorb_out* out) -> rorb_status {
          try {
            cdr::codec<T>::write(out, *static_cast<const T*>(ctx));
            return RORB_OK;
          } catch (...) {
            return RORB_CALLBACK_FAILED;
          }
        },
        const_cast<T*>(&value), little_endian_ ? 1 : 0, &b, &exc);
    if (st == RORB_CALLBACK_FAILED) throw CORBA::MARSHAL(0, CORBA::COMPLETED_NO);
    check(st, exc);
    data_.assign(b.data, b.data + b.len);
    rorb_bytes_free(b);
  }

  template <typename T> void decode(T& value) const {
    Exc exc;
    rorb_in* in = nullptr;
    check(rorb_in_from_bytes(data_.data(), data_.size(), little_endian_ ? 1 : 0, nullptr, &in,
                             &exc),
          exc);
    std::unique_ptr<rorb_in, void (*)(rorb_in*)> guard(in, rorb_in_release);
    cdr::codec<T>::read(in, value);
    check_in(in);
  }

  const unsigned char* data() const { return data_.data(); }
  size_t size() const { return data_.size(); }
  void set(const unsigned char* data, size_t len) { data_.assign(data, data + len); }
  void clear() { data_.clear(); }

  static bool is_little_endian() {
    const uint16_t one = 1;
    return *reinterpret_cast<const unsigned char*>(&one) == 1;
  }

 private:
  bool little_endian_;
  std::vector<unsigned char> data_;
};

}  // namespace classic
}  // namespace rustorb

#endif  // RUSTORB_CLASSIC_DETAIL_CDR_H
