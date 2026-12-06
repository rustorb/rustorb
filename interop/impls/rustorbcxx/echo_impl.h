// The InteropTest::Echo servant of the rustorb classic C++ server, on the
// classic IDL to C++ mapping. Behaves as the comments in
// idl/InteropTest.idl say.
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORBCXX_ECHO_IMPL_H
#define RUSTORBCXX_ECHO_IMPL_H

#include <mutex>
#include <string>
#include <vector>

#include "InteropTestRC.h"

class EchoImpl : public virtual POA_InteropTest::Echo {
 public:
  explicit EchoImpl(CORBA::ORB_ptr orb) : orb_(CORBA::ORB::_duplicate(orb)) {}

  // --- basic types ---
  CORBA::Boolean echo_boolean(CORBA::Boolean v) override { return v; }
  CORBA::Octet echo_octet(CORBA::Octet v) override { return v; }
  CORBA::Char echo_char(CORBA::Char v) override { return v; }
  CORBA::WChar echo_wchar(CORBA::WChar v) override { return v; }
  CORBA::Short echo_short(CORBA::Short v) override { return v; }
  CORBA::UShort echo_ushort(CORBA::UShort v) override { return v; }
  CORBA::Long echo_long(CORBA::Long v) override { return v; }
  CORBA::ULong echo_ulong(CORBA::ULong v) override { return v; }
  CORBA::LongLong echo_longlong(CORBA::LongLong v) override { return v; }
  CORBA::ULongLong echo_ulonglong(CORBA::ULongLong v) override { return v; }
  CORBA::Float echo_float(CORBA::Float v) override { return v; }
  CORBA::Double echo_double(CORBA::Double v) override { return v; }
  char* echo_string(const char* v) override { return CORBA::string_dup(v); }
  CORBA::WChar* echo_wstring(const CORBA::WChar* v) override { return CORBA::wstring_dup(v); }

  // --- constructed types ---
  InteropTest::Color echo_color(InteropTest::Color v) override { return v; }
  InteropTest::Point echo_point(const InteropTest::Point& v) override { return v; }
  InteropTest::Record* echo_record(const InteropTest::Record& v) override {
    return new InteropTest::Record(v);
  }
  InteropTest::RecordSeq* echo_records(const InteropTest::RecordSeq& v) override {
    return new InteropTest::RecordSeq(v);
  }
  InteropTest::Value* echo_value(const InteropTest::Value& v) override {
    return new InteropTest::Value(v);
  }
  InteropTest::Shade* echo_shade(const InteropTest::Shade& v) override {
    return new InteropTest::Shade(v);
  }
  InteropTest::LongArray_slice* echo_long_array(const InteropTest::LongArray v) override {
    return InteropTest::LongArray_dup(v);
  }
  InteropTest::Matrix_slice* echo_matrix(const InteropTest::Matrix v) override {
    return InteropTest::Matrix_dup(v);
  }
  InteropTest::LongSeq* echo_long_seq(const InteropTest::LongSeq& v) override {
    return new InteropTest::LongSeq(v);
  }
  InteropTest::StringSeq* echo_string_seq(const InteropTest::StringSeq& v) override {
    return new InteropTest::StringSeq(v);
  }
  InteropTest::OctetSeq* echo_octets(const InteropTest::OctetSeq& v) override {
    return new InteropTest::OctetSeq(v);
  }

  // --- parameter modes ---
  CORBA::Long swap(CORBA::Long& a, CORBA::Long& b) override {
    CORBA::Long sum = a + b;
    std::swap(a, b);
    return sum;
  }

  CORBA::Long divide(CORBA::Long a, CORBA::Long b, CORBA::Long& remainder) override {
    if (b == 0) throw InteropTest::DivideByZero();
    remainder = a % b;
    return a / b;
  }

  void make(CORBA::Long x, InteropTest::Point& p, InteropTest::Record_out r) override {
    p.x = x;
    p.y = -x;
    r = new InteropTest::Record;
    r->id = x;
    r->name = ("r" + std::to_string(x)).c_str();
    r->hue = InteropTest::BLUE;
    r->pos = p;
    r->values.length(2);
    r->values[0] = x;
    r->values[1] = x + 1;
    r->active = true;
  }

  // --- exceptions ---
  void fail(CORBA::Long code, const char* reason) override {
    throw InteropTest::Oops(code, reason);
  }
  void fail_system() override { throw CORBA::BAD_PARAM(42, CORBA::COMPLETED_NO); }

  // --- attributes ---
  CORBA::Long counter() override {
    std::lock_guard<std::mutex> lock(mutex_);
    return counter_;
  }
  void counter(CORBA::Long v) override {
    std::lock_guard<std::mutex> lock(mutex_);
    counter_ = v;
  }
  char* name() override { return CORBA::string_dup("rustorb-interop-echo"); }

  // --- oneway ---
  void post(const char* message) override {
    std::lock_guard<std::mutex> lock(mutex_);
    posted_.push_back(message);
  }

  InteropTest::StringSeq* posted() override {
    std::lock_guard<std::mutex> lock(mutex_);
    InteropTest::StringSeq_var result = new InteropTest::StringSeq;
    result->length(static_cast<CORBA::ULong>(posted_.size()));
    for (size_t i = 0; i < posted_.size(); ++i) result[i] = posted_[i].c_str();
    posted_.clear();
    return result._retn();
  }

  // --- object references ---
  InteropTest::Echo_ptr self_ref() override { return _this(); }

  InteropTest::Echo_ptr echo_ref(InteropTest::Echo_ptr other) override {
    if (CORBA::is_nil(other)) return _this();
    return InteropTest::Echo::_duplicate(other);
  }

  CORBA::Boolean is_nil(InteropTest::Echo_ptr other) override { return CORBA::is_nil(other); }

  // --- callbacks ---
  char* call_back(InteropTest::Callback_ptr cb, const char* message) override {
    return cb->notify(message);
  }

  void register_callback(InteropTest::Callback_ptr cb) override {
    std::lock_guard<std::mutex> lock(mutex_);
    callback_ = InteropTest::Callback::_duplicate(cb);
  }

  char* trigger(const char* message) override {
    InteropTest::Callback_var cb;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      cb = callback_;
    }
    if (CORBA::is_nil(cb)) throw InteropTest::Oops(1, "no callback");
    return cb->notify(message);
  }

  // --- lifecycle ---
  void shutdown() override { orb_->shutdown(false); }

 private:
  CORBA::ORB_var orb_;
  std::mutex mutex_;
  CORBA::Long counter_ = 0;
  std::vector<std::string> posted_;
  InteropTest::Callback_var callback_;
};

#endif
