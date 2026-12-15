"""The skeletons of the ``CORBA`` module: those of the Interface Repository
(``CORBA__POA.Repository``, ``CORBA__POA.InterfaceDef``...), which come
with the IFR stubs (``CORBA._NP_load_ir``) the first time one is used.
"""


def __getattr__(name):
    if not name.startswith("__"):
        from . import CORBA

        if CORBA._ir_state is None:
            CORBA._NP_load_ir()
            try:
                return globals()[name]
            except KeyError:
                pass
    raise AttributeError("module %r has no attribute %r" % (__name__, name))
