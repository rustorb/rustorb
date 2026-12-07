// Tests of the classic C++ runtime on its own, without generated code: the
// basic types, String_var, sequences, anys and TypeCodes, CdrMemoryStream,
// the ORB and the POA, and a call through the helpers the generated stubs
// and skeletons use (with a hand-written stub and skeleton).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#include <rustorb/classic/CORBA.h>

#include <cstdlib>
#include <iostream>
#include <string>

#define CHECK(c)                                                                \
  do {                                                                          \
    if (!(c)) {                                                                 \
      std::cerr << "FAILED: " #c " at line " << __LINE__ << std::endl;          \
      std::exit(1);                                                             \
    }                                                                           \
  } while (0)

namespace {

constexpr const char* kRepoId = "IDL:rustorb.org/ClassicTest/Adder:1.0";

// What rustorb-idl -bcxx writes for
//   interface Adder { long add(in long a, in long b); string greet(in string who); };
class Adder : public virtual CORBA::Object {
 public:
  static constexpr const char* _PD_repoId = kRepoId;
  static Adder* _duplicate(Adder* p) {
    if (p) p->_rorb_ref();
    return p;
  }
  static Adder* _narrow(CORBA::Object_ptr o) { return rustorb::classic::narrow<Adder>(o); }
  static Adder* _rorb_from_handle(rorb_object* h) { return h ? new Adder(h) : nullptr; }
  explicit Adder(rorb_object* h) : CORBA::Object(h) {}

  CORBA::Long add(CORBA::Long a, CORBA::Long b) {
    CORBA::Long r = 0;
    rustorb::classic::invoke<>(
        this, "add", false,
        [&](rorb_out* o) {
          rustorb::classic::cdr::write(o, a);
          rustorb::classic::cdr::write(o, b);
        },
        [&](rorb_in* i) { rustorb::classic::cdr::read(i, r); });
    return r;
  }
  char* greet(const char* who) {
    CORBA::String_var r;
    rustorb::classic::invoke<>(
        this, "greet", false, [&](rorb_out* o) { rustorb::classic::cdr::write_string(o, who); },
        [&](rorb_in* i) { rustorb::classic::cdr::read(i, r); });
    return r._retn();
  }
};
typedef CORBA::ObjVar<Adder> Adder_var;

class AdderImpl : public virtual PortableServer::ServantBase {
 public:
  const char* _rorb_repository_id() const override { return kRepoId; }
  CORBA::Boolean _rorb_is_a(const char* id) const override {
    return std::string(id) == kRepoId || std::string(id) == "IDL:omg.org/CORBA/Object:1.0";
  }
  rorb_status _rorb_dispatch(const char* op, size_t len, rorb_in* in,
                             rorb_server_reply* reply) override {
    std::string name(op, len);
    if (name == "add") {
      return rustorb::classic::upcall(reply, [&]() -> rorb_status {
        CORBA::Long a = 0, b = 0;
        rustorb::classic::cdr::read(in, a);
        rustorb::classic::cdr::read(in, b);
        rustorb::classic::check_args(in);
        if (b == 0) throw CORBA::BAD_PARAM(7, CORBA::COMPLETED_NO);
        CORBA::Long r = a + b;
        rorb_out* o = rorb_server_reply_output(reply);
        rustorb::classic::write_results([&] { rustorb::classic::cdr::write(o, r); });
        return RORB_OK;
      });
    }
    if (name == "greet") {
      return rustorb::classic::upcall(reply, [&]() -> rorb_status {
        CORBA::String_var who;
        rustorb::classic::cdr::read(in, who);
        rustorb::classic::check_args(in);
        std::string r = "hello " + std::string(who.in());
        rorb_out* o = rorb_server_reply_output(reply);
        rustorb::classic::write_results(
            [&] { rustorb::classic::cdr::write_string(o, r.c_str()); });
        return RORB_OK;
      });
    }
    return rustorb::classic::bad_operation(reply);
  }
};

void test_strings() {
  CORBA::String_var a = CORBA::string_dup("abc");
  CORBA::String_var b = a;  // deep copy
  CHECK(b.in() != a.in() && std::string(b.in()) == "abc");
  b = "literal";  // const char*: copied
  CHECK(std::string(b.in()) == "literal");
  char* raw = a._retn();
  CHECK(a.in() == nullptr);
  CORBA::string_free(raw);
  CORBA::WString_var w = CORBA::wstring_dup(L"wide");
  CHECK(std::wstring(w.in()) == L"wide");
}

void test_sequences() {
  CORBA::StringSeq s;
  CHECK(s.length() == 0);
  s.length(3);
  s[0] = "zero";
  s[1] = CORBA::string_dup("one");
  CORBA::StringSeq t = s;
  CHECK(t.length() == 3 && std::string(t[1].in()) == "one");
  s.length(1);
  CHECK(s.length() == 1 && std::string(s[0].in()) == "zero");
  CORBA::OctetSeq o;
  o.length(4);
  for (CORBA::ULong i = 0; i < 4; ++i) o[i] = static_cast<CORBA::Octet>(i * 3);
  CHECK(o.get_buffer()[3] == 9);
}

void test_anys() {
  CORBA::Any a;
  a <<= static_cast<CORBA::Long>(-5);
  CORBA::Long l = 0;
  CHECK(a >>= l);
  CHECK(l == -5);
  CORBA::Double d = 0;
  CHECK(!(a >>= d));
  a <<= CORBA::Any::from_boolean(true);
  CORBA::Boolean bo = false;
  CHECK(a >>= CORBA::Any::to_boolean(bo));
  CHECK(bo);
  a <<= "text";
  const char* s = nullptr;
  CHECK(a >>= s);
  CHECK(std::string(s) == "text");
  CORBA::Any outer;
  outer <<= a;
  const CORBA::Any* inner = nullptr;
  CHECK(outer >>= inner);
  CHECK((*inner >>= s) && std::string(s) == "text");
  CORBA::TypeCode_var tc = a.type();
  CHECK(tc->kind() == CORBA::tk_string);
  CHECK(CORBA::_tc_long->kind() == CORBA::tk_long);

  // A String_var (and a char*) is inserted as a const char*: copied, the
  // caller keeps its string (OpenRTM's NVUtil::newNV(name, String_var)).
  CORBA::String_var sv = CORBA::string_dup("kept");
  CORBA::Any b;
  b <<= sv;
  CHECK(std::string(sv.in()) == "kept");
  CHECK((b >>= s) && std::string(s) == "kept" && s != sv.in());
  char* raw = CORBA::string_dup("raw");
  b <<= raw;
  CHECK((b >>= s) && std::string(s) == "raw" && s != raw);
  CORBA::string_free(raw);
}

void test_cdr_stream() {
  rustorb::classic::CdrMemoryStream cdr;
  CORBA::StringSeq s;
  s.length(2);
  s[0] = "a";
  s[1] = "bc";
  cdr.encode(s);
  CHECK(cdr.size() == 4 + 4 + 2 + 2 + 4 + 3);
  CORBA::StringSeq back;
  cdr.decode(back);
  CHECK(back.length() == 2 && std::string(back[1].in()) == "bc");
  rustorb::classic::CdrMemoryStream big;
  big.little_endian(false);
  big.encode(static_cast<CORBA::Long>(1));
  CHECK(big.size() == 4 && big.data()[3] == 1);
}

void test_calls(CORBA::ORB_ptr orb) {
  CORBA::Object_var obj = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var root = PortableServer::POA::_narrow(obj);
  CHECK(!CORBA::is_nil(root));
  PortableServer::POAManager_var mgr = root->the_POAManager();
  mgr->activate();
  CORBA::PolicyList policies;
  policies.length(1);
  policies[0] = root->create_id_assignment_policy(PortableServer::USER_ID);
  PortableServer::POA_var poa = root->create_POA("ClassicTest", mgr, policies);
  AdderImpl* servant = new AdderImpl;
  PortableServer::ServantBase_var owner = servant;
  PortableServer::ObjectId_var oid = PortableServer::string_to_ObjectId("Adder");
  poa->activate_object_with_id(oid.in(), servant);
  CORBA::Object_var ref = poa->id_to_reference(oid.in());
  CORBA::String_var ior = orb->object_to_string(ref);
  CHECK(std::string(ior.in()).compare(0, 4, "IOR:") == 0);

  CORBA::Object_var again = orb->string_to_object(ior);
  CHECK(again->_is_a(kRepoId));
  Adder_var adder = Adder::_narrow(again);
  CHECK(!CORBA::is_nil(adder));
  CHECK(adder->add(2, 3) == 5);
  CORBA::String_var g = adder->greet("world");
  CHECK(std::string(g.in()) == "hello world");
  try {
    adder->add(1, 0);
    CHECK(false);
  } catch (const CORBA::BAD_PARAM& e) {
    CHECK(e.minor() == 7 && e.completed() == CORBA::COMPLETED_NO);
  }
  // An operation the servant does not have.
  try {
    rustorb::classic::invoke<>(adder.in(), "nope", false, rustorb::classic::no_args{},
                               rustorb::classic::no_results{});
    CHECK(false);
  } catch (const CORBA::BAD_OPERATION&) {
  }
  poa->deactivate_object(oid.in());
  poa->destroy(true, true);
}

// resolve_initial_references("omniINSPOA"), as OpenRTM-aist uses it: an
// object activated there with an id answers to corbaloc::host:port/<id>.
void test_ins_poa(CORBA::ORB_ptr orb) {
  CORBA::Object_var obj = orb->resolve_initial_references("omniINSPOA");
  PortableServer::POA_var ins = PortableServer::POA::_narrow(obj);
  CHECK(!CORBA::is_nil(ins));
  CORBA::Object_var again = orb->resolve_initial_references("omniINSPOA");
  CHECK(again.in() == obj.in());
  PortableServer::POAManager_var mgr = ins->the_POAManager();
  mgr->activate();
  AdderImpl* servant = new AdderImpl;
  PortableServer::ServantBase_var owner = servant;
  PortableServer::ObjectId_var oid = PortableServer::string_to_ObjectId("manager");
  ins->activate_object_with_id(oid.in(), servant);
  CORBA::Object_var ref = ins->id_to_reference(oid.in());
  Adder_var direct = Adder::_narrow(ref);
  CHECK(direct->add(1, 1) == 2);

  struct Endpoint {
    std::string host;
    uint16_t port = 0;
  } ep;
  rorb_orb_endpoints(orb->_rorb_orb(), &ep, [](void* c, const char* host, size_t len, uint16_t port) {
    auto* e = static_cast<Endpoint*>(c);
    if (e->port == 0) {
      e->host.assign(host, len);
      e->port = port;
    }
  });
  CHECK(ep.port != 0);
  std::string url = "corbaloc::" + ep.host + ":" + std::to_string(ep.port) + "/manager";
  CORBA::Object_var by_url = orb->string_to_object(url.c_str());
  Adder_var adder = Adder::_narrow(by_url);
  CHECK(!CORBA::is_nil(adder));
  CHECK(adder->add(20, 22) == 42);

  // The INS object forwards to another one (OpenRTM-aist's manager with
  // Bi-Directional GIOP): calls through the corbaloc reach the target.
  CORBA::Object_var root_obj = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var root = PortableServer::POA::_narrow(root_obj);
  AdderImpl* target_servant = new AdderImpl;
  PortableServer::ServantBase_var target_owner = target_servant;
  PortableServer::ObjectId_var target_id = root->activate_object(target_servant);
  CORBA::Object_var target = root->id_to_reference(target_id.in());
  ins->deactivate_object(oid.in());
  auto* fwd = new rustorb::classic::ForwardingServant(target, kRepoId);
  PortableServer::ServantBase_var fwd_owner = fwd;
  ins->activate_object_with_id(oid.in(), fwd);
  CORBA::Object_var forwarded = orb->string_to_object(url.c_str());
  Adder_var via = Adder::_narrow(forwarded);
  CHECK(!CORBA::is_nil(via));
  CHECK(via->add(5, 6) == 11);
  root->deactivate_object(target_id.in());

  ins->deactivate_object(oid.in());
  try {
    CORBA::Object_var gone = orb->string_to_object(url.c_str());
    gone->_non_existent() ? throw CORBA::OBJECT_NOT_EXIST() : (void)0;
    CHECK(false);
  } catch (const CORBA::OBJECT_NOT_EXIST&) {
  }
}

}  // namespace

// Servant_var owns a servant reference and converts to T*; a const T_var
// binds to a "const T_ptr&" parameter (OpenRTM-aist's functors take one).
static bool is_nil_ref(const CORBA::Object_ptr& o) { return CORBA::is_nil(o); }

void test_servant_var(CORBA::ORB_ptr orb) {
  CORBA::Object_var obj = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var poa = PortableServer::POA::_narrow(obj);
  PortableServer::Servant_var<AdderImpl> servant = new AdderImpl;
  PortableServer::Servant_var<AdderImpl> copy = servant;
  CHECK(copy.in() == servant.in());
  PortableServer::ObjectId_var oid = poa->activate_object(servant);
  CORBA::Object_var ref = poa->id_to_reference(oid.in());
  const CORBA::Object_var& cref = ref;
  CHECK(!is_nil_ref(cref));
  poa->deactivate_object(oid.in());
}

int main(int argc, char** argv) {
  CORBA::ORB_var orb = CORBA::ORB_init(argc, argv);
  test_strings();
  test_sequences();
  test_anys();
  test_cdr_stream();
  test_calls(orb);
  test_ins_poa(orb);
  test_servant_var(orb);
  orb->destroy();
  std::cout << "classic runtime OK" << std::endl;
  return 0;
}
