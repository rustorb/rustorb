// The DII and the DSI of the classic C++ mapping (#287), in one process,
// on classic/tests/idl/ClassicEcho.idl: calls through CORBA::Request to a
// static servant and to a PortableServer::DynamicImplementation, the
// static stubs against the DSI servant, and the API itself (NVList,
// ExceptionList, Environment, _create_request, deferred and multiple
// requests, the order of the ServerRequest calls).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#include "ClassicEchoRC.h"

#include <atomic>
#include <chrono>
#include <cstdlib>
#include <iostream>
#include <string>
#include <thread>

#define CHECK(c)                                                                \
  do {                                                                          \
    if (!(c)) {                                                                 \
      std::cerr << "FAILED: " #c " at line " << __LINE__ << std::endl;          \
      std::exit(1);                                                             \
    }                                                                           \
  } while (0)

namespace {

std::atomic<int> notified{0};

class EchoImpl : public virtual POA_Demo::Echo {
 public:
  CORBA::Long counter_ = 0;
  char* kind() override { return CORBA::string_dup("static"); }
  CORBA::Long ping(CORBA::Long x) override { return x + 1; }
  CORBA::Long counter() override { return counter_; }
  void counter(CORBA::Long v) override { counter_ = v; }
  char* echo(const char* msg) override { return CORBA::string_dup(msg); }
  Demo::Point move(const Demo::Point& p, Demo::Point& q, Demo::Point_out r) override {
    r = q;
    q.x = p.x * 2;
    q.y = p.y * 2;
    return Demo::Point{p.x + 1, p.y + 1};
  }
  Demo::Item* roundtrip(const Demo::Item& a, Demo::Item& b, Demo::Item_out c) override {
    if (a.values.length() == 0) throw Demo::Failed("empty", 7);
    c = new Demo::Item(b);
    b = a;
    b.name = "changed";
    return new Demo::Item(a);
  }
  Demo::ItemSeq* many(const Demo::ItemSeq& items, Demo::NameSeq_out names) override {
    names = new Demo::NameSeq;
    return new Demo::ItemSeq(items);
  }
  Demo::Num* pick(const Demo::Num& n) override { return new Demo::Num(n); }
  CORBA::Any* wrap(const CORBA::Any& a, char*& s, CORBA::String_out t) override {
    t = CORBA::string_dup(s);
    CORBA::string_free(s);
    s = CORBA::string_dup("inout");
    return new CORBA::Any(a);
  }
  Demo::Base_ptr self_ref(Demo::Base_ptr b, Demo::Echo_out e) override {
    e = _this();
    return Demo::Base::_duplicate(b);
  }
  void fail(CORBA::Long code) override {
    if (code) throw Demo::Failed("fail", code);
    throw CORBA::NO_PERMISSION(3, CORBA::COMPLETED_NO);
  }
  void notify(const char*) override { ++notified; }
  Demo::Color next(Demo::Color c) override { return Demo::Color((c + 1) % 3); }
};

// The same operations through the DSI (all but many, pick and self_ref).
class DsiEcho : public PortableServer::DynamicImplementation {
 public:
  explicit DsiEcho(CORBA::ORB_ptr orb) : orb_(CORBA::ORB::_duplicate(orb)) {}

  char* _primary_interface(const PortableServer::ObjectId&, PortableServer::POA_ptr) override {
    return CORBA::string_dup("IDL:Demo/Echo:1.0");
  }
  CORBA::Boolean _is_a(const char* id) override {
    return std::string(id) == "IDL:Demo/Base:1.0" || DynamicImplementation::_is_a(id);
  }

  void invoke(CORBA::ServerRequest_ptr r) override {
    std::string op = r->operation();
    CORBA::NVList_ptr args = nullptr;
    orb_->create_list(0, args);
    CORBA::Any result;
    if (op == "ping") {
      args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_long, nullptr);
      r->arguments(args);
      CORBA::Long x = 0;
      CHECK(*args->item(0)->value() >>= x);
      // A second arguments() is BAD_INV_ORDER.
      CORBA::NVList_ptr again = nullptr;
      orb_->create_list(0, again);
      try {
        r->arguments(again);
        CHECK(false);
      } catch (const CORBA::BAD_INV_ORDER&) {
      }
      result <<= static_cast<CORBA::Long>(x + 1);
      r->set_result(result);
    } else if (op == "echo") {
      args->add_item("msg", CORBA::ARG_IN)->value()->replace(CORBA::_tc_string, nullptr);
      r->arguments(args);
      const char* msg = nullptr;
      CHECK(*args->item(0)->value() >>= msg);
      result <<= msg;
      r->set_result(result);
    } else if (op == "move") {
      args->add(CORBA::ARG_IN)->value()->replace(Demo::_tc_Point, nullptr);
      args->add(CORBA::ARG_INOUT)->value()->replace(Demo::_tc_Point, nullptr);
      args->add(CORBA::ARG_OUT)->value()->replace(Demo::_tc_Point, nullptr);
      r->arguments(args);
      const Demo::Point* p = nullptr;
      const Demo::Point* q = nullptr;
      CHECK(*args->item(0)->value() >>= p);
      CHECK(*args->item(1)->value() >>= q);
      Demo::Point rr = *q;
      *args->item(2)->value() <<= rr;
      *args->item(1)->value() <<= Demo::Point{p->x * 2, p->y * 2};
      result <<= Demo::Point{p->x + 1, p->y + 1};
      r->set_result(result);
    } else if (op == "roundtrip") {
      args->add_value("a", CORBA::Any(Demo::_tc_Item, nullptr), CORBA::ARG_IN);
      args->add_value("b", CORBA::Any(Demo::_tc_Item, nullptr), CORBA::ARG_INOUT);
      args->add_value("c", CORBA::Any(Demo::_tc_Item, nullptr), CORBA::ARG_OUT);
      r->arguments(args);
      const Demo::Item* a = nullptr;
      const Demo::Item* b = nullptr;
      CHECK(*args->item(0)->value() >>= a);
      CHECK(*args->item(1)->value() >>= b);
      if (a->values.length() == 0) {
        CORBA::Any e;
        e <<= Demo::Failed("empty", 7);
        r->set_exception(e);
        return;
      }
      Demo::Item c = *b;
      Demo::Item nb = *a;
      nb.name = "changed";
      result <<= *a;
      *args->item(2)->value() <<= c;
      *args->item(1)->value() <<= nb;
      r->set_result(result);
    } else if (op == "wrap") {
      args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_any, nullptr);
      args->add(CORBA::ARG_INOUT)->value()->replace(CORBA::_tc_string, nullptr);
      args->add(CORBA::ARG_OUT)->value()->replace(CORBA::_tc_string, nullptr);
      r->arguments(args);
      const CORBA::Any* a = nullptr;
      const char* s = nullptr;
      CHECK(*args->item(0)->value() >>= a);
      CHECK(*args->item(1)->value() >>= s);
      std::string t = s;
      *args->item(2)->value() <<= t.c_str();
      *args->item(1)->value() <<= "inout";
      result <<= *a;
      r->set_result(result);
    } else if (op == "fail") {
      args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_long, nullptr);
      r->arguments(args);
      CORBA::Long code = 0;
      CHECK(*args->item(0)->value() >>= code);
      if (code == 1) throw CORBA::NO_PERMISSION(3, CORBA::COMPLETED_NO);
      CORBA::Any e;
      if (code == 2) {
        e <<= CORBA::NO_RESOURCES(4, CORBA::COMPLETED_MAYBE);
        r->set_exception(e);
        return;
      }
      if (code == 3) {
        e <<= Demo::Failed("unknown", code);
        throw CORBA::UnknownUserException(e);
      }
      e <<= Demo::Failed("fail", code);
      r->set_exception(e);
    } else if (op == "notify") {
      args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_string, nullptr);
      r->arguments(args);
      ++notified;
    } else if (op == "next") {
      args->add(CORBA::ARG_IN)->value()->replace(Demo::_tc_Color, nullptr);
      r->arguments(args);
      Demo::Color c = Demo::RED;
      CHECK(*args->item(0)->value() >>= c);
      result <<= Demo::Color((c + 1) % 3);
      r->set_result(result);
    } else if (op == "_get_kind") {
      r->arguments(args);
      result <<= "dsi";
      r->set_result(result);
    } else if (op == "_get_counter") {
      r->arguments(args);
      result <<= counter_.load();
      r->set_result(result);
    } else if (op == "_set_counter") {
      args->add(CORBA::ARG_IN)->value()->replace(CORBA::_tc_long, nullptr);
      r->arguments(args);
      CORBA::Long v = 0;
      CHECK(*args->item(0)->value() >>= v);
      counter_ = v;
    } else {
      CORBA::release(args);
      throw CORBA::BAD_OPERATION(0, CORBA::COMPLETED_NO);
    }
  }

 private:
  CORBA::ORB_var orb_;
  std::atomic<CORBA::Long> counter_{0};
};

// An Item with every member set (its enum is not initialized otherwise).
Demo::Item blank() {
  Demo::Item i;
  i.color = Demo::RED;
  return i;
}

template <typename E> CORBA::ULong env_minor(CORBA::Request_ptr req) {
  CORBA::Exception* e = req->env()->exception();
  CHECK(e != nullptr);
  E* x = E::_downcast(e);
  CHECK(x != nullptr);
  return x->minor();
}

// The cases through the DII, against a static or a DSI servant of
// Demo::Echo. kind: what _get_kind answers.
void dii_cases(CORBA::Object_ptr target, const char* kind) {
  {
    CORBA::Request_var req = target->_request("ping");
    req->add_in_arg("x") <<= static_cast<CORBA::Long>(41);
    req->set_return_type(CORBA::_tc_long);
    req->invoke();
    CHECK(req->env()->exception() == nullptr);
    CORBA::Long r = 0;
    CHECK(req->return_value() >>= r);
    CHECK(r == 42);
    CHECK(std::string(req->operation()) == "ping");
    CHECK(req->arguments()->count() == 1);
    CHECK(std::string(req->arguments()->item(0)->name()) == "x");
    // Sent again.
    req->invoke();
    CHECK((req->return_value() >>= r) && r == 42);
  }
  {
    CORBA::Request_var req = target->_request("echo");
    req->add_in_arg() <<= "こんにちは";
    req->set_return_type(CORBA::_tc_string);
    req->invoke();
    const char* s = nullptr;
    CHECK(req->return_value() >>= s);
    CHECK(std::string(s) == "こんにちは");
  }
  {
    CORBA::Request_var req = target->_request("move");
    req->add_in_arg() <<= Demo::Point{1, 2};
    req->add_inout_arg() <<= Demo::Point{3, 4};
    req->add_out_arg().replace(Demo::_tc_Point, nullptr);
    req->set_return_type(Demo::_tc_Point);
    req->invoke();
    CHECK(req->env()->exception() == nullptr);
    const Demo::Point* m = nullptr;
    const Demo::Point* q = nullptr;
    const Demo::Point* r = nullptr;
    CHECK(req->return_value() >>= m);
    CHECK(*req->arguments()->item(1)->value() >>= q);
    CHECK(*req->arguments()->item(2)->value() >>= r);
    CHECK(m->x == 2 && m->y == 3 && q->x == 2 && q->y == 4 && r->x == 3 && r->y == 4);
  }
  {
    Demo::Item a;
    a.name = "a";
    a.color = Demo::BLUE;
    a.values.length(3);
    a.values[2] = 77;
    a.extra <<= static_cast<CORBA::Long>(5);
    a.m[1][2] = 6.5;
    Demo::Item b = blank();
    b.name = "b";
    b.extra <<= "str";
    CORBA::Request_var req = target->_request("roundtrip");
    req->add_in_arg() <<= a;
    req->add_inout_arg() <<= b;
    req->add_out_arg() <<= blank();  // a value gives the type too
    req->set_return_type(Demo::_tc_Item);
    req->exceptions()->add(Demo::_tc_Failed);
    req->invoke();
    CHECK(req->env()->exception() == nullptr);
    const Demo::Item* ret = nullptr;
    const Demo::Item* nb = nullptr;
    const Demo::Item* c = nullptr;
    CHECK(req->return_value() >>= ret);
    CHECK(*req->arguments()->item(1)->value() >>= nb);
    CHECK(*req->arguments()->item(2)->value() >>= c);
    CHECK(std::string(ret->name.in()) == "a" && ret->values[2] == 77 && ret->m[1][2] == 6.5);
    CHECK(std::string(nb->name.in()) == "changed" && nb->color == Demo::BLUE);
    CHECK(std::string(c->name.in()) == "b");

    // The user exception, in env().
    CORBA::Request_var req2 = target->_request("roundtrip");
    req2->add_in_arg() <<= blank();
    req2->add_inout_arg() <<= b;
    req2->add_out_arg() <<= blank();
    req2->set_return_type(Demo::_tc_Item);
    req2->exceptions()->add(Demo::_tc_Failed);
    req2->invoke();
    CORBA::UnknownUserException* u = CORBA::UnknownUserException::_downcast(req2->env()->exception());
    CHECK(u != nullptr);
    const Demo::Failed* f = nullptr;
    CHECK(u->exception() >>= f);
    CHECK(f->code == 7 && std::string(f->reason.in()) == "empty");
  }
  {
    CORBA::Request_var req = target->_request("wrap");
    CORBA::Any inner;
    inner <<= static_cast<CORBA::Double>(2.5);
    req->add_in_arg() <<= inner;
    req->add_inout_arg() <<= "in";
    req->add_out_arg().replace(CORBA::_tc_string, nullptr);
    req->set_return_type(CORBA::_tc_any);
    req->invoke();
    const CORBA::Any* got = nullptr;
    CHECK(req->return_value() >>= got);
    CORBA::Double d = 0;
    CHECK((*got >>= d) && d == 2.5);
    const char* s = nullptr;
    const char* t = nullptr;
    CHECK(*req->arguments()->item(1)->value() >>= s);
    CHECK(*req->arguments()->item(2)->value() >>= t);
    CHECK(std::string(s) == "inout" && std::string(t) == "in");
  }
  {
    // A user exception that is not in the list: UNKNOWN.
    CORBA::Request_var req = target->_request("fail");
    req->add_in_arg() <<= static_cast<CORBA::Long>(5);
    req->invoke();
    CHECK(env_minor<CORBA::UNKNOWN>(req) == 0x4f4d0001u);
    // In the list.
    req->exceptions()->add(Demo::_tc_Failed);
    req->invoke();
    CORBA::UnknownUserException* u = CORBA::UnknownUserException::_downcast(req->env()->exception());
    CHECK(u != nullptr);
    const Demo::Failed* f = nullptr;
    CHECK((u->exception() >>= f) && f->code == 5);
  }
  {
    CORBA::Request_var req = target->_request("fail");
    req->add_in_arg() <<= static_cast<CORBA::Long>(0);
    req->invoke();
    // A system exception (NO_PERMISSION from the static servant; UNKNOWN
    // from the DSI one, whose Failed is not in the list).
    CORBA::SystemException* e = CORBA::SystemException::_downcast(req->env()->exception());
    CHECK(e != nullptr);
  }
  {
    CORBA::Request_var req = target->_request("next");
    req->add_in_arg() <<= Demo::BLUE;
    req->set_return_type(Demo::_tc_Color);
    req->invoke();
    Demo::Color c = Demo::BLUE;
    CHECK((req->return_value() >>= c) && c == Demo::RED);
  }
  {
    CORBA::Request_var set = target->_request("_set_counter");
    set->add_in_arg() <<= static_cast<CORBA::Long>(9);
    set->invoke();
    CHECK(set->env()->exception() == nullptr);
    CORBA::Request_var get = target->_request("_get_counter");
    get->set_return_type(CORBA::_tc_long);
    get->invoke();
    CORBA::Long v = 0;
    CHECK((get->return_value() >>= v) && v == 9);
    CORBA::Request_var k = target->_request("_get_kind");
    k->set_return_type(CORBA::_tc_string);
    k->invoke();
    const char* s = nullptr;
    CHECK((k->return_value() >>= s) && std::string(s) == kind);
  }
  {
    int before = notified.load();
    CORBA::Request_var req = target->_request("notify");
    req->add_in_arg() <<= "hi";
    req->send_oneway();
    CHECK(req->env()->exception() == nullptr);
    for (int i = 0; i < 2000 && notified.load() == before; ++i) {
      std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    CHECK(notified.load() == before + 1);
  }
  {
    // An operation the servant does not have.
    CORBA::Request_var req = target->_request("no_such_op");
    req->invoke();
    CHECK(CORBA::BAD_OPERATION::_downcast(req->env()->exception()) != nullptr);
  }
  {
    // send_deferred and get_response.
    CORBA::Request_var req = target->_request("ping");
    req->add_in_arg() <<= static_cast<CORBA::Long>(1);
    req->set_return_type(CORBA::_tc_long);
    try {
      req->get_response();
      CHECK(false);
    } catch (const CORBA::BAD_INV_ORDER&) {
    }
    req->send_deferred();
    try {
      req->send_deferred();
      CHECK(false);
    } catch (const CORBA::BAD_INV_ORDER&) {
    }
    while (!req->poll_response()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    req->get_response();
    CORBA::Long r = 0;
    CHECK((req->return_value() >>= r) && r == 2);
  }
}

// The static stubs against the DSI servant.
void static_to_dsi(CORBA::Object_ptr obj) {
  Demo::Echo_var e = Demo::Echo::_narrow(obj);
  CHECK(!CORBA::is_nil(e));
  CHECK(obj->_is_a("IDL:Demo/Base:1.0"));
  CHECK(e->ping(1) == 2);
  CORBA::String_var s = e->echo("abc");
  CHECK(std::string(s.in()) == "abc");
  Demo::Point p{1, 2}, q{3, 4}, r{0, 0};
  Demo::Point m = e->move(p, q, r);
  CHECK(m.x == 2 && q.x == 2 && r.x == 3);
  Demo::Item a = blank();
  a.name = "a";
  a.values.length(1);
  Demo::Item b = blank();
  b.name = "b";
  Demo::Item_var c;
  Demo::Item_var ret = e->roundtrip(a, b, c.out());
  CHECK(std::string(ret->name.in()) == "a" && std::string(b.name.in()) == "changed" &&
        std::string(c->name.in()) == "b");
  try {
    Demo::Item empty = blank();
    Demo::Item_var c2;
    Demo::Item_var r2 = e->roundtrip(empty, b, c2.out());
    CHECK(false);
  } catch (const Demo::Failed& f) {
    CHECK(f.code == 7);
  }
  try {
    e->fail(1);
    CHECK(false);
  } catch (const CORBA::NO_PERMISSION& x) {
    CHECK(x.minor() == 3);
  }
  try {
    e->fail(2);
    CHECK(false);
  } catch (const CORBA::NO_RESOURCES& x) {
    CHECK(x.minor() == 4 && x.completed() == CORBA::COMPLETED_MAYBE);
  }
  try {
    e->fail(3);
    CHECK(false);
  } catch (const Demo::Failed& f) {
    CHECK(f.code == 3 && std::string(f.reason.in()) == "unknown");
  }
  try {
    e->fail(9);
    CHECK(false);
  } catch (const Demo::Failed& f) {
    CHECK(f.code == 9);
  }
  CORBA::String_var io = CORBA::string_dup("x");
  CORBA::String_var t;
  CORBA::Any in;
  in <<= "w";
  CORBA::Any_var w = e->wrap(in, io.inout(), t.out());
  const char* ws = nullptr;
  CHECK((w.in() >>= ws) && std::string(ws) == "w");
  CHECK(std::string(io.in()) == "inout" && std::string(t.in()) == "x");
  CHECK(e->next(Demo::RED) == Demo::GREEN);
  e->counter(5);
  CHECK(e->counter() == 5);
  CORBA::String_var k = e->kind();
  CHECK(std::string(k.in()) == "dsi");
  try {
    Demo::Num n;
    n.l(1);
    Demo::Num_var x = e->pick(n);
    CHECK(false);
  } catch (const CORBA::BAD_OPERATION&) {
  }
}

void api_cases(CORBA::ORB_ptr orb, CORBA::Object_ptr target) {
  // NVList.
  CORBA::NVList_var list;
  orb->create_list(0, list.out());
  CHECK(list->count() == 0);
  list->add_value("a", CORBA::Any(), CORBA::ARG_IN);
  list->add_item_consume(CORBA::string_dup("b"), CORBA::ARG_OUT);
  CORBA::Any* v = new CORBA::Any;
  *v <<= static_cast<CORBA::Long>(3);
  list->add_value_consume(CORBA::string_dup("c"), v, CORBA::ARG_INOUT);
  CHECK(list->count() == 3);
  CHECK(std::string(list->item(1)->name()) == "b" && list->item(1)->flags() == CORBA::ARG_OUT);
  CHECK(list->item(2)->value() == v);
  list->remove(0);
  CHECK(list->count() == 2 && std::string(list->item(0)->name()) == "b");
  try {
    list->item(2);
    CHECK(false);
  } catch (const CORBA::Bounds&) {
  }
  try {
    list->remove(5);
    CHECK(false);
  } catch (const CORBA::Bounds&) {
  }
  try {
    CORBA::NVList_var bad;
    orb->create_list(-1, bad.out());
    CHECK(false);
  } catch (const CORBA::BAD_PARAM&) {
  }

  // ExceptionList.
  CORBA::ExceptionList_var exc;
  orb->create_exception_list(exc.out());
  exc->add(Demo::_tc_Failed);
  CHECK(exc->count() == 1 && exc->item(0)->kind() == CORBA::tk_except);
  try {
    exc->item(1);
    CHECK(false);
  } catch (const CORBA::Bounds&) {
  }
  exc->remove(0);
  CHECK(exc->count() == 0);

  // Environment.
  CORBA::Environment_var env;
  orb->create_environment(env.out());
  CHECK(env->exception() == nullptr);
  env->exception(new CORBA::BAD_PARAM(1, CORBA::COMPLETED_NO));
  CHECK(CORBA::BAD_PARAM::_downcast(env->exception()) != nullptr);
  env->clear();
  CHECK(env->exception() == nullptr);

  // _create_request with a result NamedValue and an exception list.
  CORBA::NVList_var args;
  orb->create_list(1, args.out());
  *args->add(CORBA::ARG_IN)->value() <<= static_cast<CORBA::Long>(6);
  CORBA::NamedValue_var result;
  orb->create_named_value(result.out());
  result->value()->replace(CORBA::_tc_long, nullptr);
  CORBA::ExceptionList_var excs;
  orb->create_exception_list(excs.out());
  excs->add(Demo::_tc_Failed);
  CORBA::Request_var req;
  target->_create_request(nullptr, "ping", args, result, excs, nullptr, req.out(), 0);
  CHECK(req->arguments() == args.in() && req->result() == result.in());
  req->invoke();
  CORBA::Long r = 0;
  CHECK((*result->value() >>= r) && r == 7);
  CHECK(req->target() == target);
  CORBA::Request_var req2;
  target->_create_request(nullptr, "_get_counter", nullptr, nullptr, req2.out(), 0);
  req2->set_return_type(CORBA::_tc_long);
  req2->invoke();
  CHECK(req2->return_value() >>= r);

  // Contexts are not supported.
  try {
    CORBA::Context_var ctx;
    orb->get_default_context(ctx.out());
    CHECK(false);
  } catch (const CORBA::NO_IMPLEMENT&) {
  }
  try {
    req->ctx();
    CHECK(false);
  } catch (const CORBA::NO_IMPLEMENT&) {
  }

  // A typed any without a value cannot be sent.
  {
    CORBA::Request_var bad = target->_request("ping");
    bad->add_in_arg().replace(CORBA::_tc_long, nullptr);
    bad->set_return_type(CORBA::_tc_long);
    bad->invoke();
    CHECK(CORBA::BAD_PARAM::_downcast(bad->env()->exception()) != nullptr);
  }
  // Nor can an any be made with a value from a void*.
  try {
    CORBA::Long x = 1;
    CORBA::Any bad(CORBA::_tc_long, &x);
    CHECK(false);
  } catch (const CORBA::NO_IMPLEMENT&) {
  }

  // Multiple deferred requests.
  CORBA::ORB::RequestSeq reqs;
  reqs.length(3);
  for (CORBA::ULong i = 0; i < 3; ++i) {
    reqs[i] = target->_request("ping");
    reqs[i]->add_in_arg() <<= static_cast<CORBA::Long>(10 * i);
    reqs[i]->set_return_type(CORBA::_tc_long);
  }
  orb->send_multiple_requests_deferred(reqs);
  CORBA::Long sum = 0;
  for (int i = 0; i < 3; ++i) {
    CORBA::Request_var done;
    orb->get_next_response(done.out());
    done->get_response();
    CORBA::Long x = 0;
    CHECK(done->return_value() >>= x);
    sum += x;
  }
  CHECK(sum == 0 + 10 + 20 + 3);
  CHECK(!orb->poll_next_response());
  try {
    CORBA::Request_var none;
    orb->get_next_response(none.out());
    CHECK(false);
  } catch (const CORBA::BAD_INV_ORDER&) {
  }
  int before = notified.load();
  CORBA::ORB::RequestSeq ones;
  ones.length(2);
  for (CORBA::ULong i = 0; i < 2; ++i) {
    ones[i] = target->_request("notify");
    ones[i]->add_in_arg() <<= "x";
  }
  orb->send_multiple_requests_oneway(ones);
  for (int i = 0; i < 2000 && notified.load() < before + 2; ++i) {
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
  CHECK(notified.load() == before + 2);

  // A system exception in an any.
  CORBA::Any sa;
  sa <<= CORBA::TRANSIENT(2, CORBA::COMPLETED_NO);
  CORBA::TypeCode_var st = sa.type();
  CHECK(st->kind() == CORBA::tk_except &&
        std::string(st->id()) == "IDL:omg.org/CORBA/TRANSIENT:1.0");

  // A local object has no DII.
  try {
    CORBA::Request_var none = orb->_request("x");
    CHECK(false);
  } catch (const CORBA::NO_IMPLEMENT&) {
  }
}

}  // namespace

int main(int argc, char** argv) {
  CORBA::ORB_var orb = CORBA::ORB_init(argc, argv);
  CORBA::Object_var o = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var poa = PortableServer::POA::_narrow(o);
  PortableServer::POAManager_var mgr = poa->the_POAManager();
  mgr->activate();

  PortableServer::Servant_var<EchoImpl> impl = new EchoImpl;
  PortableServer::ObjectId_var sid = poa->activate_object(impl);
  CORBA::Object_var stat = poa->id_to_reference(sid.in());
  // Through an IOR, so that calls go over the wire.
  CORBA::String_var stat_ior = orb->object_to_string(stat);
  CORBA::Object_var stat_ref = orb->string_to_object(stat_ior);

  PortableServer::Servant_var<DsiEcho> dsi = new DsiEcho(orb);
  PortableServer::ObjectId_var did = poa->activate_object(dsi);
  CORBA::Object_var dyn = poa->id_to_reference(did.in());
  CORBA::String_var dyn_ior = orb->object_to_string(dyn);
  CHECK(std::string(dyn_ior.in()).rfind("IOR:", 0) == 0);
  CORBA::Object_var dyn_ref = orb->string_to_object(dyn_ior);

  std::cout << "DII -> static" << std::endl;
  dii_cases(stat_ref, "static");
  std::cout << "DII -> DSI" << std::endl;
  dii_cases(dyn_ref, "dsi");
  std::cout << "static -> DSI" << std::endl;
  static_to_dsi(dyn_ref);
  std::cout << "API" << std::endl;
  api_cases(orb, stat_ref);

  // _this() of a DSI servant.
  CORBA::Object_var self = dsi->_this();
  CHECK(self->_is_equivalent(dyn));

  orb->destroy();
  std::cout << "classic DII/DSI OK" << std::endl;
  return 0;
}
