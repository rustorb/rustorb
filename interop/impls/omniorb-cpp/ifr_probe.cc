// The omniORB C++ probe of run-ifr-probe.sh: reads an Interface Repository
// through omniORB's own IFR stubs (the CORBA::Repository of the standard
// C++ mapping) and calls _get_interface() on Echo servers. It prints the
// same lines as impls/omniorbpy/ifr_probe.py (see there for the format).
//
//   ifr_probe [--dump] [--naming CORBALOC] [OBJECT ...] [ORB options]

// omniORB declares its IFR stubs when this is defined (omniORB user's
// guide, "Interface Repository").
#define ENABLE_CLIENT_IR_SUPPORT
#include <omniORB4/CORBA.h>
#include <omniORB4/Naming.hh>

#include <algorithm>

#include <cstdio>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

namespace {

CORBA::ORB_var orb;
DynamicAny::DynAnyFactory_var dyn_factory;

const char* const TK_NAMES[] = {
    "null", "void", "short", "long", "ushort", "ulong", "float", "double",
    "boolean", "char", "octet", "any", "TypeCode", "Principal", "objref",
    "struct", "union", "enum", "string", "sequence", "array", "alias",
    "except", "longlong", "ulonglong", "longdouble", "wchar", "wstring",
    "fixed", "value", "value_box", "native", "abstract_interface",
    "local_interface",
};

// The DefinitionKind enumerators without their "dk_" prefix, in order.
const char* const DK_NAMES[] = {
    "none", "all", "Attribute", "Constant", "Exception", "Interface",
    "Module", "Operation", "Typedef", "Alias", "Struct", "Union", "Enum",
    "Primitive", "String", "Sequence", "Array", "Repository", "Wstring",
    "Fixed", "Value", "ValueBox", "ValueMember", "Native",
    "AbstractInterface", "LocalInterface",
};

std::string kind_name(CORBA::TypeCode_ptr tc) { return TK_NAMES[tc->kind()]; }

bool named(const std::string& k) {
  return k == "objref" || k == "struct" || k == "union" || k == "enum" || k == "alias" ||
         k == "except" || k == "value" || k == "value_box" || k == "native" ||
         k == "abstract_interface" || k == "local_interface";
}

std::string num(unsigned long long v) { return std::to_string(v); }

std::string tc_str(CORBA::TypeCode_ptr tc) {
  std::string k = kind_name(tc);
  if (named(k)) return k + ":" + tc->id();
  if (k == "string" || k == "wstring")
    return tc->length() ? k + "<" + num(tc->length()) + ">" : k;
  if (k == "sequence") {
    CORBA::TypeCode_var inner = tc->content_type();
    std::string s = tc_str(inner);
    return tc->length() ? "sequence<" + s + "," + num(tc->length()) + ">" : "sequence<" + s + ">";
  }
  if (k == "array") {
    CORBA::TypeCode_var inner = tc->content_type();
    return "array<" + tc_str(inner) + "," + num(tc->length()) + ">";
  }
  if (k == "fixed")
    return "fixed<" + num(tc->fixed_digits()) + "," + std::to_string(tc->fixed_scale()) + ">";
  return k;
}

CORBA::TypeCode_ptr unalias(CORBA::TypeCode_ptr tc) {
  CORBA::TypeCode_var t = CORBA::TypeCode::_duplicate(tc);
  while (t->kind() == CORBA::tk_alias) t = t->content_type();
  return t._retn();
}

std::string utf8(CORBA::ULong c) {
  std::string s;
  if (c < 0x80) {
    s += static_cast<char>(c);
  } else if (c < 0x800) {
    s += static_cast<char>(0xc0 | (c >> 6));
    s += static_cast<char>(0x80 | (c & 0x3f));
  } else {
    s += static_cast<char>(0xe0 | (c >> 12));
    s += static_cast<char>(0x80 | ((c >> 6) & 0x3f));
    s += static_cast<char>(0x80 | (c & 0x3f));
  }
  return s;
}

std::string floating(double v, int digits) {
  char buf[64];
  std::snprintf(buf, sizeof buf, "%.*g", digits, v);
  std::string s = buf;
  if (s.find_first_of(".en") == std::string::npos) s += ".0";  // as Python's repr
  return s;
}

// An any's value, as value_str in ifr_probe.py prints it.
std::string value_str(const CORBA::Any& a) {
  CORBA::TypeCode_var tc0 = a.type();
  CORBA::TypeCode_var tc = unalias(tc0);
  // The value under the unaliased TypeCode, so that the extraction
  // operators of the basic types apply.
  CORBA::Any v(a);
  v.type(tc);
  switch (tc->kind()) {
    case CORBA::tk_boolean: {
      CORBA::Boolean b;
      v >>= CORBA::Any::to_boolean(b);
      return b ? "TRUE" : "FALSE";
    }
    case CORBA::tk_char: {
      CORBA::Char c;
      v >>= CORBA::Any::to_char(c);
      return std::string(1, c);
    }
    case CORBA::tk_wchar: {
      CORBA::WChar c;
      v >>= CORBA::Any::to_wchar(c);
      return utf8(c);
    }
    case CORBA::tk_octet: {
      CORBA::Octet o;
      v >>= CORBA::Any::to_octet(o);
      return num(o);
    }
    case CORBA::tk_short: { CORBA::Short x; v >>= x; return std::to_string(x); }
    case CORBA::tk_ushort: { CORBA::UShort x; v >>= x; return num(x); }
    case CORBA::tk_long: { CORBA::Long x; v >>= x; return std::to_string(x); }
    case CORBA::tk_ulong: { CORBA::ULong x; v >>= x; return num(x); }
    case CORBA::tk_longlong: { CORBA::LongLong x; v >>= x; return std::to_string(x); }
    case CORBA::tk_ulonglong: { CORBA::ULongLong x; v >>= x; return num(x); }
    case CORBA::tk_float: { CORBA::Float x; v >>= x; return floating(x, 9); }
    case CORBA::tk_double: { CORBA::Double x; v >>= x; return floating(x, 17); }
    case CORBA::tk_longdouble: {
      CORBA::LongDouble x;
      v >>= x;
      return floating(static_cast<double>(x), 17);
    }
    case CORBA::tk_string: {
      const char* s;
      v >>= s;
      return s;
    }
    case CORBA::tk_wstring: {
      const CORBA::WChar* s;
      v >>= s;
      std::string out;
      for (; *s; ++s) out += utf8(*s);
      return out;
    }
    case CORBA::tk_fixed: {
      // DynFixed::get_value gives the digits as text.
      DynamicAny::DynAny_var d = dyn_factory->create_dyn_any(v);
      DynamicAny::DynFixed_var f = DynamicAny::DynFixed::_narrow(d);
      CORBA::String_var digits = f->get_value();
      d->destroy();
      std::string text = digits.in();
      std::string::size_type dot = text.find('.');
      std::string::size_type have = dot == std::string::npos ? 0 : text.size() - dot - 1;
      CORBA::UShort scale = tc->fixed_scale();
      if (scale > have) text += (dot == std::string::npos ? "." : "") + std::string(scale - have, '0');
      return text;
    }
    case CORBA::tk_enum: {
      DynamicAny::DynAny_var d = dyn_factory->create_dyn_any(v);
      DynamicAny::DynEnum_var e = DynamicAny::DynEnum::_narrow(d);
      CORBA::String_var s = e->get_as_string();
      d->destroy();
      return s.in();
    }
    default:
      return "?" + kind_name(tc);
  }
}

std::string exc(const CORBA::SystemException& e) {
  char buf[64];
  std::snprintf(buf, sizeof buf, " minor 0x%08lx", static_cast<unsigned long>(e.minor()));
  return std::string(e._name()) + buf;
}

void out(int depth, const std::string& text) { std::cout << std::string(2 * depth, ' ') << text << "\n"; }

template <class F>
void line(int depth, const std::string& label, F f) {
  std::string text;
  try {
    text = f();
  } catch (const CORBA::SystemException& e) {
    text = "!" + exc(e);
  }
  out(depth, label + " " + text);
}

// f()'s sequence, or nothing after printing the exception it raised.
template <class Seq, class F>
Seq* items(int depth, const std::string& label, F f) {
  try {
    return f();
  } catch (const CORBA::SystemException& e) {
    out(depth, label + " !" + exc(e));
    return new Seq;
  }
}

template <class Seq>
std::string ids(const Seq& seq) {
  std::string s;
  for (CORBA::ULong i = 0; i < seq.length(); ++i) {
    CORBA::String_var id = seq[i]->id();
    s += (i ? " " : "") + std::string(id.in());
  }
  return s.empty() ? "-" : s;
}

std::string op_mode(CORBA::OperationMode m) { return m == CORBA::OP_ONEWAY ? "OP_ONEWAY" : "OP_NORMAL"; }

std::string attr_mode(CORBA::AttributeMode m) {
  return m == CORBA::ATTR_READONLY ? "ATTR_READONLY" : "ATTR_NORMAL";
}

std::string param_mode(CORBA::ParameterMode m) {
  return m == CORBA::PARAM_IN ? "in" : m == CORBA::PARAM_OUT ? "out" : "inout";
}

std::string type_of(CORBA::IDLType_ptr t) {
  CORBA::TypeCode_var tc = t->type();
  return tc_str(tc);
}

bool is_container(const std::string& k) {
  return k == "Module" || k == "Struct" || k == "Union" || k == "Exception" || k == "Interface" ||
         k == "AbstractInterface" || k == "LocalInterface" || k == "Value";
}

void dump(CORBA::Container_ptr container, int depth) {
  CORBA::ContainedSeq_var contents = container->contents(CORBA::dk_all, true);
  for (CORBA::ULong i = 0; i < contents->length(); ++i) {
    CORBA::Contained_ptr c = contents[i];
    std::string kind;
    try {
      kind = DK_NAMES[c->def_kind()];
    } catch (const CORBA::SystemException& e) {
      CORBA::String_var name = c->absolute_name();
      CORBA::String_var id = c->id();
      out(depth, std::string("? ") + name.in() + " " + id.in() + " def_kind " + exc(e));
      continue;
    }
    CORBA::String_var name = c->absolute_name();
    CORBA::String_var id = c->id();
    CORBA::String_var version = c->version();
    out(depth, kind + " " + name.in() + " " + id.in() + " " + version.in());
    int sub = depth + 2;
    if (kind == "Constant") {
      CORBA::ConstantDef_var d = CORBA::ConstantDef::_narrow(c);
      line(sub, "type", [&] { CORBA::TypeCode_var t = d->type(); return tc_str(t); });
      line(sub, "value", [&] { CORBA::Any_var a = d->value(); return value_str(a.in()); });
    } else if (kind == "Struct" || kind == "Exception") {
      CORBA::StructMemberSeq_var ms = items<CORBA::StructMemberSeq>(sub, "members", [&] {
        if (kind == "Struct") return CORBA::StructDef::_narrow(c)->members();
        return CORBA::ExceptionDef::_narrow(c)->members();
      });
      for (CORBA::ULong m = 0; m < ms->length(); ++m)
        out(sub, std::string("member ") + ms[m].name.in() + " " + tc_str(ms[m].type));
    } else if (kind == "Union") {
      CORBA::UnionDef_var d = CORBA::UnionDef::_narrow(c);
      line(sub, "discriminator", [&] { CORBA::TypeCode_var t = d->discriminator_type(); return tc_str(t); });
      CORBA::UnionMemberSeq_var ms =
          items<CORBA::UnionMemberSeq>(sub, "members", [&] { return d->members(); });
      for (CORBA::ULong m = 0; m < ms->length(); ++m) {
        CORBA::TypeCode_var lt = ms[m].label.type();
        std::string label = lt->kind() == CORBA::tk_octet ? "default" : value_str(ms[m].label);
        out(sub, "case " + label + " " + ms[m].name.in() + " " + tc_str(ms[m].type));
      }
    } else if (kind == "Enum") {
      CORBA::EnumDef_var d = CORBA::EnumDef::_narrow(c);
      line(sub, "members", [&] {
        CORBA::EnumMemberSeq_var ms = d->members();
        std::string s;
        for (CORBA::ULong m = 0; m < ms->length(); ++m) s += (m ? " " : "") + std::string(ms[m].in());
        return s;
      });
    } else if (kind == "Alias") {
      CORBA::AliasDef_var d = CORBA::AliasDef::_narrow(c);
      line(sub, "original", [&] { CORBA::IDLType_var t = d->original_type_def(); return type_of(t); });
    } else if (kind == "ValueBox") {
      CORBA::ValueBoxDef_var d = CORBA::ValueBoxDef::_narrow(c);
      line(sub, "original", [&] { CORBA::IDLType_var t = d->original_type_def(); return type_of(t); });
    } else if (kind == "Interface" || kind == "AbstractInterface" || kind == "LocalInterface") {
      CORBA::InterfaceDef_var d = CORBA::InterfaceDef::_narrow(c);
      line(sub, "bases", [&] { CORBA::InterfaceDefSeq_var b = d->base_interfaces(); return ids(b.in()); });
    } else if (kind == "Operation") {
      CORBA::OperationDef_var d = CORBA::OperationDef::_narrow(c);
      line(sub, "result", [&] { CORBA::TypeCode_var t = d->result(); return tc_str(t); });
      line(sub, "mode", [&] { return op_mode(d->mode()); });
      CORBA::ParDescriptionSeq_var ps =
          items<CORBA::ParDescriptionSeq>(sub, "params", [&] { return d->params(); });
      for (CORBA::ULong p = 0; p < ps->length(); ++p)
        out(sub, "param " + param_mode(ps[p].mode) + " " + ps[p].name.in() + " " + tc_str(ps[p].type));
      line(sub, "raises", [&] { CORBA::ExceptionDefSeq_var e = d->exceptions(); return ids(e.in()); });
      line(sub, "contexts", [&] {
        CORBA::ContextIdSeq_var cs = d->contexts();
        std::string s;
        for (CORBA::ULong k = 0; k < cs->length(); ++k) s += (k ? " " : "") + std::string(cs[k].in());
        return s.empty() ? std::string("-") : s;
      });
    } else if (kind == "Attribute") {
      CORBA::AttributeDef_var d = CORBA::AttributeDef::_narrow(c);
      line(sub, "type", [&] { CORBA::TypeCode_var t = d->type(); return tc_str(t); });
      line(sub, "mode", [&] { return attr_mode(d->mode()); });
    } else if (kind == "ValueMember") {
      CORBA::ValueMemberDef_var d = CORBA::ValueMemberDef::_narrow(c);
      line(sub, "type", [&] { CORBA::TypeCode_var t = d->type(); return tc_str(t); });
      line(sub, "access",
           [&] { return std::string(d->access() == CORBA::PUBLIC_MEMBER ? "public" : "private"); });
    } else if (kind == "Value") {
      CORBA::ValueDef_var d = CORBA::ValueDef::_narrow(c);
      line(sub, "base", [&] {
        CORBA::ValueDef_var b = d->base_value();
        if (CORBA::is_nil(b)) return std::string("-");
        CORBA::String_var bid = b->id();
        return std::string(bid.in());
      });
      line(sub, "abstract_bases", [&] { CORBA::ValueDefSeq_var b = d->abstract_base_values(); return ids(b.in()); });
      line(sub, "supported", [&] { CORBA::InterfaceDefSeq_var b = d->supported_interfaces(); return ids(b.in()); });
      out(sub, "flags abstract=" + num(d->is_abstract()) + " custom=" + num(d->is_custom()) +
                   " truncatable=" + num(d->is_truncatable()));
      CORBA::InitializerSeq_var is =
          items<CORBA::InitializerSeq>(sub, "initializers", [&] { return d->initializers(); });
      for (CORBA::ULong k = 0; k < is->length(); ++k) {
        std::string args;
        for (CORBA::ULong m = 0; m < is[k].members.length(); ++m)
          args += (m ? ", " : "") + tc_str(is[k].members[m].type) + " " + is[k].members[m].name.in();
        out(sub, std::string("factory ") + is[k].name.in() + "(" + args + ")");
      }
    }
    if (is_container(kind)) {
      CORBA::Container_var sub_container = CORBA::Container::_narrow(c);
      dump(sub_container, depth + 1);
    }
  }
}

template <class F>
std::string outcome(F f) {
  try {
    return "-> " + f();
  } catch (const CORBA::SystemException& e) {
    return exc(e);
  } catch (const CORBA::UserException& e) {
    return e._name();
  }
}

std::string found(CORBA::Contained_ptr c) {
  if (CORBA::is_nil(c)) return "-";
  CORBA::String_var name = c->absolute_name();
  return std::string(DK_NAMES[c->def_kind()]) + " " + name.in();
}

void repository_checks(CORBA::Repository_ptr repo) {
  const char* echo_id = "IDL:rustorb.org/InteropTest/Echo:1.0";
  std::cout << "lookup_id Echo " << outcome([&] {
    CORBA::Contained_var c = repo->lookup_id(echo_id);
    return found(c);
  }) << "\n";
  std::cout << "lookup_id unknown " << outcome([&] {
    CORBA::Contained_var c = repo->lookup_id("IDL:no/such:1.0");
    return found(c);
  }) << "\n";
  std::cout << "lookup ::InteropTest::Point " << outcome([&] {
    CORBA::Contained_var c = repo->lookup("::InteropTest::Point");
    return found(c);
  }) << "\n";
  std::cout << "lookup InteropTest::Echo::echo_long " << outcome([&] {
    CORBA::Contained_var c = repo->lookup("InteropTest::Echo::echo_long");
    return found(c);
  }) << "\n";
  std::cout << "lookup_name Color " << outcome([&] {
    CORBA::ContainedSeq_var cs = repo->lookup_name("Color", -1, CORBA::dk_all, false);
    std::vector<std::string> names;
    for (CORBA::ULong i = 0; i < cs->length(); ++i) {
      CORBA::String_var n = cs[i]->absolute_name();
      names.push_back(n.in());
    }
    std::sort(names.begin(), names.end());
    std::string s;
    for (size_t i = 0; i < names.size(); ++i) s += (i ? " " : "") + names[i];
    return s;
  }) << "\n";
  std::cout << "get_primitive pk_long " << outcome([&] {
    CORBA::PrimitiveDef_var p = repo->get_primitive(CORBA::pk_long);
    return type_of(p);
  }) << "\n";
  std::cout << "get_canonical_typecode Record " << outcome([&] {
    CORBA::Contained_var c = repo->lookup_id("IDL:rustorb.org/InteropTest/Record:1.0");
    CORBA::StructDef_var record = CORBA::StructDef::_narrow(c);
    CORBA::TypeCode_var t = record->type();
    CORBA::TypeCode_var tc = repo->get_canonical_typecode(t);
    return tc_str(tc) + " members=" + num(tc->member_count());
  }) << "\n";
  CORBA::Contained_var c = repo->lookup_id(echo_id);
  CORBA::InterfaceDef_var echo = CORBA::InterfaceDef::_narrow(c);
  std::cout << "is_a Echo " << outcome([&] { return std::string(echo->is_a(echo_id) ? "True" : "False"); })
            << "\n";
  std::cout << "describe_interface Echo " << outcome([&] {
    CORBA::InterfaceDef::FullInterfaceDescription_var fid = echo->describe_interface();
    return std::string(fid->id.in()) + " operations=" + num(fid->operations.length()) +
           " attributes=" + num(fid->attributes.length()) + " first=" + fid->operations[0].name.in();
  }) << "\n";
  std::cout << "describe Echo " << outcome([&] {
    CORBA::Contained::Description_var d = echo->describe();
    return std::string(DK_NAMES[d->kind]);
  }) << "\n";
  std::cout << "create_struct " << outcome([&] {
    CORBA::StructMemberSeq none;
    CORBA::StructDef_var s = repo->create_struct("IDL:X:1.0", "X", "1.0", none);
    return std::string("created");
  }) << "\n";
  std::cout << "destroy " << outcome([&] {
    echo->destroy();
    return std::string("None");
  }) << "\n";
}

}  // namespace

int main(int argc, char** argv) {
  orb = CORBA::ORB_init(argc, argv);
  bool dump_repo = false;
  std::string naming = "corbaloc::naming:2809/NameService";
  std::vector<std::string> objects;
  for (int i = 1; i < argc; ++i) {
    if (std::strcmp(argv[i], "--dump") == 0) dump_repo = true;
    else if (std::strcmp(argv[i], "--naming") == 0 && i + 1 < argc) naming = argv[++i];
    else objects.push_back(argv[i]);
  }
  CORBA::Object_var obj = orb->resolve_initial_references("DynAnyFactory");
  dyn_factory = DynamicAny::DynAnyFactory::_narrow(obj);

  if (dump_repo) {
    obj = orb->resolve_initial_references("InterfaceRepository");
    CORBA::Repository_var repo = CORBA::Repository::_narrow(obj);
    std::cout << "== dump\n";
    dump(repo, 0);
    std::cout << "== repository\n";
    repository_checks(repo);
  }
  if (!objects.empty()) {
    obj = orb->string_to_object(naming.c_str());
    CosNaming::NamingContext_var nc = CosNaming::NamingContext::_narrow(obj);
    std::cout << "== get_interface\n";
    for (const std::string& name : objects) {
      CosNaming::Name n;
      std::string::size_type start = 0;
      while (start <= name.size()) {
        std::string::size_type slash = name.find('/', start);
        if (slash == std::string::npos) slash = name.size();
        n.length(n.length() + 1);
        n[n.length() - 1].id = name.substr(start, slash - start).c_str();
        n[n.length() - 1].kind = "";
        start = slash + 1;
      }
      CORBA::Object_var target = nc->resolve(n);
      std::cout << name << " " << outcome([&] {
        CORBA::InterfaceDef_var i = target->_get_interface();
        if (CORBA::is_nil(i)) return std::string("-");
        CORBA::String_var id = i->id();
        return std::string(id.in());
      }) << "\n";
    }
  }
  std::cout.flush();
  orb->destroy();
  return 0;
}
