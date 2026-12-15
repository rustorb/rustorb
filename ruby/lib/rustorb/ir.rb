# frozen_string_literal: true

# The Interface Repository classes of the CORBA module (CORBA::Repository,
# CORBA::InterfaceDef, ... and the skeletons POA::CORBA::*), generated with
# rustorb-idl -bruby from rustorb-ifr's InterfaceRepository.idl
# (rustorb/ir/InterfaceRepositoryC.rb and S.rb, see rake ir). They are
# loaded the first time a name of theirs is used, so that programs that do
# not use an Interface Repository do not pay for them.
#
# Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

require "monitor"

module Rustorb
  module IR
    @lock = Monitor.new
    @loaded = false

    # Loads the classes; false if they were already (being) loaded.
    def self.load
      @lock.synchronize do
        return false if @loaded

        @loaded = true
        require "rustorb/ir/InterfaceRepositoryC"
        require "rustorb/ir/InterfaceRepositoryS"
        true
      end
    end
  end
end

module CORBA
  def self.const_missing(name)
    return const_get(name) if Rustorb::IR.load && const_defined?(name, false)

    super
  end

  class Object
    # Sends _interface: the target's CORBA::InterfaceDef in its Interface
    # Repository, or nil. The server raises CORBA::INTF_REPOS when it has
    # none.
    def _get_interface
      ref = _native_ref.get_interface
      ref && CORBA::InterfaceDef._unchecked_narrow(CORBA::Object._from_ref(ref))
    end
  end

  class LocalObject
    # A local object has no interface: CORBA::NO_IMPLEMENT.
    def _get_interface
      raise CORBA::NO_IMPLEMENT.new("_get_interface of a local object", 0, CORBA::COMPLETED_NO)
    end
  end

  class ORB
    # The parameters of an Interface Repository operation (a
    # CORBA::OperationDef): a CORBA::NVList with one CORBA::NamedValue per
    # parameter, in order, with its name, mode (ARG_IN, ARG_OUT, ARG_INOUT)
    # and an any of its type without a value.
    def create_operation_list(oper)
      raise CORBA::BAD_PARAM.new("create_operation_list of nil", 0, CORBA::COMPLETED_NO) if oper.nil?

      oper = CORBA::OperationDef._unchecked_narrow(oper)
      flags = { CORBA::PARAM_IN => CORBA::ARG_IN, CORBA::PARAM_OUT => CORBA::ARG_OUT,
                CORBA::PARAM_INOUT => CORBA::ARG_INOUT }
      list = CORBA::NVList.new
      oper.params.each do |p|
        list.add_value(p.name, CORBA::Any.to_any(nil, p.type), flags.fetch(p.mode))
      end
      list
    end
  end
end

module POA
  def self.const_missing(name)
    return const_get(name) if name == :CORBA && Rustorb::IR.load && const_defined?(name, false)

    super
  end
end
