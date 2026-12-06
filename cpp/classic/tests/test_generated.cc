// The classic C++ mapping through generated code (rustorb-idl -bcxx): a
// client and a servant of classic/tests/idl/ClassicEcho.idl, in one
// process ("both", the ctest classic_generated), or as "server <ior file>"
// and "client <ior>".
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#include "ClassicEchoRC.h"
#include <cassert>
#include <fstream>
#include <thread>
#include <iostream>

#define CHECK(c) do { if (!(c)) { std::cerr << "FAILED: " #c " at line " << __LINE__ << std::endl; std::exit(1); } } while (0)

class EchoImpl : public virtual POA_Demo::Echo {
 public:
  CORBA::Long counter_ = 0;
  char* kind() override { return CORBA::string_dup("echo"); }
  CORBA::Long ping(CORBA::Long x) override { return x + 1; }
  CORBA::Long counter() override { return counter_; }
  void counter(CORBA::Long v) override { counter_ = v; }
  char* echo(const char* msg) override { return CORBA::string_dup(msg); }
  Demo::Point move(const Demo::Point& p, Demo::Point& q, Demo::Point_out r) override {
    r.x = q.x; r.y = q.y; q.x = p.x * 2; q.y = p.y * 2;
    Demo::Point ret; ret.x = p.x + 1; ret.y = p.y + 1; return ret;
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
    names->length(items.length());
    for (CORBA::ULong i = 0; i < items.length(); ++i) (*names)[i] = items[i].name;
    return new Demo::ItemSeq(items);
  }
  Demo::Num* pick(const Demo::Num& n) override {
    Demo::Num* r = new Demo::Num;
    if (n._d() == Demo::RED) r->s("was red"); else r->l(5);
    return r;
  }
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
  void fail(CORBA::Long code) override { if (code) throw Demo::Failed("fail", code); throw CORBA::NO_PERMISSION(3, CORBA::COMPLETED_NO); }
  void notify(const char* what) override { std::cout << "notify " << what << std::endl; }
  Demo::Color next(Demo::Color c) override { return Demo::Color((c + 1) % 3); }
};

int client(CORBA::ORB_ptr orb, const char* ior) {
  CORBA::Object_var obj = orb->string_to_object(ior);
  Demo::Echo_var e = Demo::Echo::_narrow(obj);
  CHECK(!CORBA::is_nil(e));
  CORBA::String_var k = e->kind();
  CHECK(std::string(k.in()) == "echo");
  CHECK(e->ping(41) == 42);
  e->counter(9); CHECK(e->counter() == 9);
  CORBA::String_var s = e->echo("こんにちは");
  CHECK(std::string(s.in()) == "こんにちは");
  Demo::Point p{1, 2}, q{3, 4}, r{0, 0};
  Demo::Point m = e->move(p, q, r);
  CHECK(m.x == 2 && m.y == 3 && q.x == 2 && q.y == 4 && r.x == 3 && r.y == 4);
  Demo::Item a; a.name = "a"; a.color = Demo::BLUE; a.values.length(3); a.values[2] = 77; a.extra <<= (CORBA::Long)5;
  a.m[1][2] = 6.5; a.pts.length(1); a.pts[0].x = 9;
  Demo::Item b; b.name = "b"; b.extra <<= "str";
  Demo::Item_var c;
  Demo::Item_var ret = e->roundtrip(a, b, c.out());
  CHECK(std::string(ret->name.in()) == "a" && ret->values[2] == 77 && ret->m[1][2] == 6.5 && ret->pts[0].x == 9);
  CORBA::Long lv = 0; CHECK(ret->extra >>= lv); CHECK(lv == 5);
  CHECK(std::string(b.name.in()) == "changed" && b.color == Demo::BLUE);
  const char* cs = nullptr; CHECK(c->extra >>= cs); CHECK(std::string(cs) == "str");
  try { Demo::Item empty; Demo::Item_var c2; Demo::Item_var r2 = e->roundtrip(empty, b, c2.out()); CHECK(false); }
  catch (const Demo::Failed& f) { CHECK(f.code == 7 && std::string(f.reason.in()) == "empty"); }
  Demo::ItemSeq items; items.length(2); items[0] = a; items[1].name = "x";
  Demo::NameSeq_var names;
  Demo::ItemSeq_var many = e->many(items, names.out());
  CHECK(many->length() == 2 && names->length() == 2 && std::string(names[1].in()) == "x");
  Demo::Num n; n.l(3); CHECK(n._d() == Demo::RED);
  Demo::Num_var pn = e->pick(n); CHECK(std::string(pn->s()) == "was red");
  Demo::Num n2; n2.p(Demo::Point{1, 1}); Demo::Num_var pn2 = e->pick(n2); CHECK(pn2->l() == 5);
  CORBA::Any any; any <<= a;
  CORBA::String_var io = CORBA::string_dup("in");
  CORBA::String_var t;
  CORBA::Any_var wrapped = e->wrap(any, io.inout(), t.out());
  const Demo::Item* ip = nullptr; CHECK(wrapped >>= ip); CHECK(std::string(ip->name.in()) == "a");
  CHECK(std::string(io.in()) == "inout" && std::string(t.in()) == "in");
  Demo::Echo_var e2;
  Demo::Base_var b2 = e->self_ref(e.in(), e2.out());
  CHECK(!CORBA::is_nil(b2) && !CORBA::is_nil(e2) && b2->ping(1) == 2 && e2->ping(2) == 3);
  try { e->fail(5); CHECK(false); } catch (const Demo::Failed& f) { CHECK(f.code == 5); }
  try { e->fail(0); CHECK(false); } catch (const CORBA::NO_PERMISSION& x) { CHECK(x.minor() == 3); }
  e->notify("bye");
  CHECK(e->next(Demo::BLUE) == Demo::RED);
  CORBA::Any ea; ea <<= Demo::GREEN; Demo::Color col; CHECK(ea >>= col); CHECK(col == Demo::GREEN);
  CORBA::Any oa; oa <<= e.in(); Demo::Echo_ptr ep = nullptr; CHECK(oa >>= ep); CHECK(ep->ping(0) == 1);
  CHECK(std::string(Demo::GREETING) == "hello" && Demo::ANSWER == 42);
  CHECK(Demo::_tc_Item->kind() == CORBA::tk_struct);
  std::cout << "client OK" << std::endl;
  return 0;
}

int main(int argc, char** argv) {
  CORBA::ORB_var orb = CORBA::ORB_init(argc, argv);
  std::string mode = argc > 1 ? argv[1] : "both";
  if (mode == "client") { int r = client(orb, argv[2]); orb->destroy(); return r; }
  CORBA::Object_var o = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var poa = PortableServer::POA::_narrow(o);
  PortableServer::POAManager_var mgr = poa->the_POAManager();
  mgr->activate();
  EchoImpl* impl = new EchoImpl;
  PortableServer::ObjectId_var id = poa->activate_object(impl);
  impl->_remove_ref();
  CORBA::Object_var ref = poa->id_to_reference(id.in());
  CORBA::String_var ior = orb->object_to_string(ref);
  if (mode == "server") {
    std::ofstream(argv[2]) << ior.in();
    orb->run();
    return 0;
  }
  int r = client(orb, ior);
  orb->destroy();
  return r;
}
