// The test cases of the rustorb classic C++ client, the same as those of the
// other clients (case names included), on the classic IDL to C++ mapping.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORBCXX_CASES_H
#define RUSTORBCXX_CASES_H

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cwchar>
#include <functional>
#include <iostream>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "InteropTestRC.h"

struct CheckFailed {
  std::string message;
};

#define CHECK(cond)                                                                         \
  do {                                                                                      \
    if (!(cond))                                                                            \
      throw CheckFailed{std::string("line ") + std::to_string(__LINE__) + ": " #cond};      \
  } while (0)

class Runner {
 public:
  void run(const std::string& name, const std::function<void()>& fn) {
    try {
      fn();
      ++passed_;
      std::cout << "ok   " << name << std::endl;
      return;
    } catch (const CheckFailed& e) {
      fail(name, e.message);
    } catch (const CORBA::SystemException& e) {
      std::ostringstream os;
      os << "unexpected " << e._name() << " (minor " << e.minor() << ")";
      fail(name, os.str());
    } catch (const CORBA::Exception& e) {
      std::ostringstream os;
      os << "unexpected " << e;
      fail(name, os.str());
    } catch (const std::exception& e) {
      fail(name, e.what());
    }
  }

  const std::vector<std::string>& failed() const { return failed_; }

  void summary() const {
    std::cout << "\n" << passed_ << " passed, " << failed_.size() << " failed" << std::endl;
    if (!failed_.empty()) {
      std::cout << "failed: ";
      for (size_t i = 0; i < failed_.size(); ++i) std::cout << (i ? ", " : "") << failed_[i];
      std::cout << std::endl;
    }
  }

 private:
  void fail(const std::string& name, const std::string& why) {
    failed_.push_back(name);
    std::cout << "FAIL " << name << ": " << why << std::endl;
  }

  int passed_ = 0;
  std::vector<std::string> failed_;
};

template <typename F> void expect_raises(F fn) {
  fn();  // must throw; the caller catches the expected type
  throw CheckFailed{"expected exception was not raised"};
}

class CallbackImpl : public virtual POA_InteropTest::Callback {
 public:
  char* notify(const char* message) override {
    std::lock_guard<std::mutex> lock(mutex_);
    received_.push_back(message);
    return CORBA::string_dup(("ack:" + std::string(message)).c_str());
  }
  std::vector<std::string> received() {
    std::lock_guard<std::mutex> lock(mutex_);
    return received_;
  }

 private:
  std::mutex mutex_;
  std::vector<std::string> received_;
};

// The classic mapping has no ==; these compare as the IDL says.
namespace eq {
using namespace InteropTest;
inline bool str(const char* a, const char* b) { return std::string(a ? a : "") == (b ? b : ""); }
inline bool wstr(const CORBA::WChar* a, const CORBA::WChar* b) {
  return std::wcscmp(a ? a : L"", b ? b : L"") == 0;
}
template <typename S, typename F> bool seq(const S& a, const S& b, F same) {
  if (a.length() != b.length()) return false;
  for (CORBA::ULong i = 0; i < a.length(); ++i)
    if (!same(a[i], b[i])) return false;
  return true;
}
template <typename S> bool seq(const S& a, const S& b) {
  return seq(a, b, [](const auto& x, const auto& y) { return x == y; });
}
inline bool point(const Point& a, const Point& b) { return a.x == b.x && a.y == b.y; }
inline bool record(const Record& a, const Record& b) {
  return a.id == b.id && str(a.name, b.name) && a.hue == b.hue && point(a.pos, b.pos) &&
         seq(a.values, b.values) && a.active == b.active;
}
inline bool records(const RecordSeq& a, const RecordSeq& b) { return seq(a, b, record); }
inline bool value(const Value& a, const Value& b) {
  if (a._d() != b._d()) return false;
  switch (a._d()) {
    case 1: return a.l() == b.l();
    case 2: return str(a.s(), b.s());
    case 3: return point(a.p(), b.p());
    case 4:
    case 5: return seq(a.seq(), b.seq());
    default: return a.flag() == b.flag();
  }
}
inline bool shade(const Shade& a, const Shade& b) {
  if (a._d() != b._d()) return false;
  switch (a._d()) {
    case RED: return a.level() == b.level();
    case GREEN: return str(a.label(), b.label());
    default: return true;
  }
}
}  // namespace eq

inline InteropTest::Record make_record(CORBA::Long id, const std::string& name,
                                       InteropTest::Color c, InteropTest::Point pos,
                                       std::vector<CORBA::Long> values, bool active) {
  InteropTest::Record r;
  r.id = id;
  r.name = name.c_str();
  r.hue = c;
  r.pos = pos;
  r.values.length(static_cast<CORBA::ULong>(values.size()));
  for (size_t i = 0; i < values.size(); ++i) r.values[static_cast<CORBA::ULong>(i)] = values[i];
  r.active = active;
  return r;
}

inline InteropTest::Point make_point(double x, double y) {
  InteropTest::Point p;
  p.x = x;
  p.y = y;
  return p;
}

template <typename T, typename F>
void echo_values(Runner& r, const char* op, std::vector<T> values, F call) {
  for (size_t i = 0; i < values.size(); ++i) {
    T v = values[i];
    r.run(std::string(op) + "[" + std::to_string(i) + "]", [&]() { CHECK(call(v) == v); });
  }
}

// Runs every case against echo; poa is where the callback object goes.
inline void run_cases(Runner& r, InteropTest::Echo_ptr echo, PortableServer::POA_ptr poa) {
  using namespace InteropTest;

  // --- basic types ---
  echo_values<CORBA::Boolean>(r, "echo_boolean", {true, false},
                              [&](CORBA::Boolean v) { return echo->echo_boolean(v); });
  echo_values<CORBA::Octet>(r, "echo_octet", {0, 0x7f, 0xff},
                            [&](CORBA::Octet v) { return echo->echo_octet(v); });
  echo_values<CORBA::Char>(r, "echo_char", {'a', '\0', '~'},
                           [&](CORBA::Char v) { return echo->echo_char(v); });
  echo_values<CORBA::WChar>(r, "echo_wchar", {L'a', L'あ', L'é'},
                            [&](CORBA::WChar v) { return echo->echo_wchar(v); });
  echo_values<CORBA::Short>(r, "echo_short", {0, -32768, 32767},
                            [&](CORBA::Short v) { return echo->echo_short(v); });
  echo_values<CORBA::UShort>(r, "echo_ushort", {0, 65535},
                             [&](CORBA::UShort v) { return echo->echo_ushort(v); });
  echo_values<CORBA::Long>(r, "echo_long", {0, -2147483647 - 1, 2147483647, MAGIC},
                           [&](CORBA::Long v) { return echo->echo_long(v); });
  echo_values<CORBA::ULong>(r, "echo_ulong", {0, 4294967295u},
                            [&](CORBA::ULong v) { return echo->echo_ulong(v); });
  echo_values<CORBA::LongLong>(r, "echo_longlong",
                               {0, -9223372036854775807LL - 1, 9223372036854775807LL},
                               [&](CORBA::LongLong v) { return echo->echo_longlong(v); });
  echo_values<CORBA::ULongLong>(r, "echo_ulonglong", {0, 18446744073709551615ULL},
                                [&](CORBA::ULongLong v) { return echo->echo_ulonglong(v); });
  echo_values<CORBA::Double>(r, "echo_double", {0.0, -1.5, 1e300, std::ldexp(1.0, -1074)},
                             [&](CORBA::Double v) { return echo->echo_double(v); });
  echo_values<std::string>(r, "echo_string", {"", "hello", std::string(10000, 'x'), "caf\xc3\xa9"},
                           [&](const std::string& v) {
                             CORBA::String_var s = echo->echo_string(v.c_str());
                             return std::string(s.in());
                           });
  // U+1F980 is sent as a surrogate pair, as the other clients do.
  echo_values<std::wstring>(r, "echo_wstring", {L"", L"hello", L"こんにちは", L"\U0001F980"},
                            [&](const std::wstring& v) {
                              CORBA::WString_var s = echo->echo_wstring(v.c_str());
                              return std::wstring(s.in());
                            });
  echo_values<CORBA::Float>(r, "echo_float",
                            {0.0f, -1.5f, 3.4028234663852886e38f, 1.1754943508222875e-38f},
                            [&](CORBA::Float v) { return echo->echo_float(v); });

  // --- constructed types ---
  Point p = make_point(1.25, -2.5);
  Record rec = make_record(7, "seven", GREEN, p, {1, -2, 3}, true);
  Record rec2 = make_record(-1, "", RED, make_point(0.0, 0.0), {}, false);

  r.run("echo_color", [&]() {
    for (Color c : {RED, GREEN, BLUE}) CHECK(echo->echo_color(c) == c);
  });
  r.run("echo_point", [&]() { CHECK(eq::point(echo->echo_point(p), p)); });
  r.run("echo_record", [&]() {
    Record_var got = echo->echo_record(rec);
    CHECK(eq::record(got.in(), rec));
  });
  r.run("echo_records", [&]() {
    RecordSeq seq;
    seq.length(3);
    seq[0] = rec;
    seq[1] = rec2;
    seq[2] = rec;
    RecordSeq_var got = echo->echo_records(seq);
    CHECK(eq::records(got.in(), seq));
  });
  r.run("echo_records[empty]", [&]() {
    RecordSeq_var got = echo->echo_records(RecordSeq());
    CHECK(got->length() == 0);
  });
  r.run("echo_records[large]", [&]() {
    const CORBA::Long n = 400;
    const Color colors[] = {RED, GREEN, BLUE};
    RecordSeq seq;
    seq.length(n);
    for (CORBA::Long i = 0; i < n; ++i) {
      seq[i] = make_record(i, "r" + std::to_string(i), colors[i % 3],
                           make_point(i + 0.5, -0.25 * i), {i, i + 1}, i % 2 == 0);
    }
    RecordSeq_var got = echo->echo_records(seq);
    CHECK(eq::records(got.in(), seq));
  });

  std::vector<Value> values(7);
  values[0].l(-5);
  values[1].s("union");
  values[2].p(p);
  {
    LongSeq s;
    s.length(2);
    s[0] = 1;
    s[1] = 2;
    values[3].seq(s);
    values[3]._d(4);
    values[4].seq(LongSeq());
    values[4]._d(5);
  }
  values[5].flag(true);
  values[5]._d(99);
  values[6].flag(false);
  values[6]._d(0);
  for (size_t i = 0; i < values.size(); ++i) {
    r.run("echo_value[" + std::to_string(i) + "]", [&]() {
      Value_var got = echo->echo_value(values[i]);
      CHECK(eq::value(got.in(), values[i]));
    });
  }

  std::vector<Shade> shades(3);
  shades[0].level(200);
  shades[1].label("leaf");
  shades[2]._default();
  shades[2]._d(BLUE);
  for (size_t i = 0; i < shades.size(); ++i) {
    r.run("echo_shade[" + std::to_string(i) + "]", [&]() {
      Shade_var got = echo->echo_shade(shades[i]);
      CHECK(eq::shade(got.in(), shades[i]));
    });
  }

  r.run("echo_long_array", [&]() {
    LongArray a = {1, -1, 2147483647, 0};
    LongArray_slice* got = echo->echo_long_array(a);
    bool same = std::equal(a, a + 4, got);
    LongArray_free(got);
    CHECK(same);
  });
  r.run("echo_matrix", [&]() {
    Matrix m = {{1.0, 2.0, 3.0}, {-4.0, 0.5, 1e-9}};
    Matrix_slice* got = echo->echo_matrix(m);
    bool same = true;
    for (int i = 0; i < 2; ++i)
      for (int j = 0; j < 3; ++j) same = same && got[i][j] == m[i][j];
    Matrix_free(got);
    CHECK(same);
  });
  r.run("echo_long_seq", [&]() {
    LongSeq seq;
    seq.length(1000);
    for (CORBA::Long i = 0; i < 1000; ++i) seq[i] = i - 500;
    LongSeq_var got = echo->echo_long_seq(seq);
    CHECK(eq::seq(got.in(), seq));
  });
  r.run("echo_long_seq[empty]", [&]() {
    LongSeq_var got = echo->echo_long_seq(LongSeq());
    CHECK(got->length() == 0);
  });
  r.run("echo_string_seq", [&]() {
    StringSeq seq;
    seq.length(3);
    seq[0] = "a";
    seq[1] = "";
    seq[2] = "ccc";
    StringSeq_var got = echo->echo_string_seq(seq);
    CHECK(eq::seq(got.in(), seq, [](const CORBA::String_var& a, const CORBA::String_var& b) {
      return eq::str(a, b);
    }));
  });
  r.run("echo_octets", [&]() {
    OctetSeq seq;
    seq.length(256);
    for (int i = 0; i < 256; ++i) seq[i] = static_cast<CORBA::Octet>(i);
    OctetSeq_var got = echo->echo_octets(seq);
    CHECK(eq::seq(got.in(), seq));
  });
  r.run("echo_octets[large]", [&]() {
    OctetSeq seq;
    seq.length(300000);
    for (int i = 0; i < 300000; ++i) seq[i] = static_cast<CORBA::Octet>(i % 251);
    OctetSeq_var got = echo->echo_octets(seq);
    CHECK(eq::seq(got.in(), seq));
  });

  // --- parameter modes ---
  r.run("swap", [&]() {
    CORBA::Long a = 3, b = -10;
    CHECK(echo->swap(a, b) == -7);
    CHECK(a == -10 && b == 3);
  });
  r.run("divide", [&]() {
    CORBA::Long rem = 0;
    CHECK(echo->divide(17, 5, rem) == 3 && rem == 2);
    CHECK(echo->divide(-17, 5, rem) == -3 && rem == -2);
    try {
      expect_raises([&]() { echo->divide(1, 0, rem); });
    } catch (const DivideByZero&) {
    }
  });
  r.run("make", [&]() {
    Point pt;
    Record_var rc;
    echo->make(12, pt, rc.out());
    CHECK(eq::point(pt, make_point(12.0, -12.0)));
    CHECK(eq::record(rc.in(), make_record(12, "r12", BLUE, make_point(12.0, -12.0), {12, 13}, true)));
  });

  // --- exceptions ---
  r.run("fail", [&]() {
    try {
      expect_raises([&]() { echo->fail(7, "boom"); });
    } catch (const Oops& e) {
      CHECK(e.code == 7 && eq::str(e.reason, "boom"));
    }
  });
  r.run("fail_system", [&]() {
    try {
      expect_raises([&]() { echo->fail_system(); });
    } catch (const CORBA::BAD_PARAM& e) {
      CHECK(e.minor() == 42 && e.completed() == CORBA::COMPLETED_NO);
    }
  });

  // --- attributes ---
  r.run("attribute counter", [&]() {
    echo->counter(41);
    CHECK(echo->counter() == 41);
    echo->counter(-1);
    CHECK(echo->counter() == -1);
  });
  r.run("attribute name", [&]() {
    CORBA::String_var n = echo->name();
    CHECK(eq::str(n, "rustorb-interop-echo"));
  });

  // --- object references ---
  r.run("self_ref", [&]() {
    Echo_var ref = echo->self_ref();
    CHECK(ref->_is_equivalent(echo));
    CHECK(ref->echo_long(5) == 5);
  });
  r.run("echo_ref", [&]() {
    Echo_var a = echo->echo_ref(echo);
    CHECK(a->_is_equivalent(echo));
    Echo_var b = echo->echo_ref(Echo::_nil());
    CHECK(b->_is_equivalent(echo));
  });
  r.run("is_nil", [&]() {
    CHECK(echo->is_nil(Echo::_nil()));
    CHECK(!echo->is_nil(echo));
  });

  // --- callbacks ---
  CallbackImpl* cb_servant = new CallbackImpl;
  PortableServer::ServantBase_var cb_owner = cb_servant;
  PortableServer::ObjectId_var oid = PortableServer::string_to_ObjectId("Callback");
  poa->activate_object_with_id(oid.in(), cb_servant);
  CORBA::Object_var cb_obj = poa->id_to_reference(oid.in());
  Callback_var cb = Callback::_narrow(cb_obj);

  r.run("call_back", [&]() {
    CORBA::String_var got = echo->call_back(cb, "hi");
    CHECK(eq::str(got, "ack:hi"));
  });
  r.run("register_callback/trigger", [&]() {
    echo->register_callback(cb);
    CORBA::String_var got = echo->trigger("later");
    CHECK(eq::str(got, "ack:later"));
    auto received = cb_servant->received();
    CHECK(!received.empty() && received.back() == "later");
  });

  // --- oneway ---
  // Last, as in the other clients (the number of posted() polls depends on
  // timing).
  r.run("oneway post", [&]() {
    StringSeq_var drained = echo->posted();
    std::vector<std::string> sent = {"one", "two", "three"};
    for (auto& m : sent) echo->post(m.c_str());
    std::vector<std::string> got;
    auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(5);
    while (got.size() < sent.size() && std::chrono::steady_clock::now() < deadline) {
      StringSeq_var batch = echo->posted();
      for (CORBA::ULong i = 0; i < batch->length(); ++i) got.push_back(batch[i].in());
      std::this_thread::sleep_for(std::chrono::milliseconds(50));
    }
    // Oneway requests may be dispatched concurrently, so order is not checked.
    std::sort(got.begin(), got.end());
    std::sort(sent.begin(), sent.end());
    CHECK(got == sent);
  });
}

#endif
