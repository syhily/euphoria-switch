// Targeted queries against an analyzed program.
// args: <command> <args...>
//   decomp  <addr>[,<addr>...]        decompile functions containing the addresses, print to stdout
//   callers <addr>[,<addr>...]        list functions calling the function at addr (direct calls)
//   calls   <addr>                    list direct call targets inside the function at addr
//   vtable  <addr> [offset]           list indirect calls (*reg+off) inside the function at addr
//   xrefs   <addr>                    list references to addr
//   func    <addr>                    print function name, entry, size for addr
//   sym     <name>                    print the address of a symbol/label/function by name
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.DecompileOptions;
import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.FunctionManager;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;
import ghidra.program.model.symbol.Reference;
import ghidra.program.model.symbol.ReferenceManager;
import ghidra.program.model.symbol.Symbol;
import ghidra.program.model.symbol.SymbolIterator;
import ghidra.program.model.symbol.SymbolTable;

public class Q extends GhidraScript {
    private Address[] addrs(String[] args, int from) {
        Address[] out = new Address[args.length - from];
        for (int i = from; i < args.length; i++) {
            String s = args[i].replace("0x", "");
            out[i - from] = toAddr(Long.parseLong(s, 16));
        }
        return out;
    }

    private String funcName(FunctionManager fm, Address a) {
        Function f = fm.getFunctionContaining(a);
        return f == null ? "<none>" : f.getName() + "@" + f.getEntryPoint();
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        if (args.length == 0) return;
        String cmd = args[0];
        FunctionManager fm = currentProgram.getFunctionManager();
        ReferenceManager rm = currentProgram.getReferenceManager();
        SymbolTable st = currentProgram.getSymbolTable();
        switch (cmd) {
            case "func": {
                for (Address a : addrs(args, 1)) {
                    Function f = fm.getFunctionContaining(a);
                    println(a + " -> " + (f == null ? "<no function>" : f.getName() + " entry=" + f.getEntryPoint() + " size=" + f.getBody().getNumAddresses()));
                }
                break;
            }
            case "decomp": {
                DecompInterface ifc = new DecompInterface();
                ifc.setOptions(new DecompileOptions());
                ifc.openProgram(currentProgram);
                for (Address a : addrs(args, 1)) {
                    Function f = fm.getFunctionContaining(a);
                    if (f == null) { println("// no function at " + a); continue; }
                    DecompileResults res = ifc.decompileFunction(f, 120, monitor);
                    println("// ===== " + f.getName() + " @ " + f.getEntryPoint() + " =====");
                    if (res != null && res.decompileCompleted()) println(res.getDecompiledFunction().getC());
                    else println("// failed: " + (res != null ? res.getErrorMessage() : "null"));
                }
                ifc.dispose();
                break;
            }
            case "callers": {
                for (Address a : addrs(args, 1)) {
                    Function f = fm.getFunctionAt(a);
                    if (f == null) f = fm.getFunctionContaining(a);
                    if (f == null) { println("// no function at " + a); continue; }
                    println("// callers of " + f.getName() + "@" + f.getEntryPoint());
                    for (Reference r : rm.getReferencesTo(f.getEntryPoint())) {
                        if (r.getReferenceType().isCall()) println("  " + r.getFromAddress() + " in " + funcName(fm, r.getFromAddress()));
                    }
                    // also callers that jump into the body (secondary entry points)
                    ghidra.program.model.address.AddressIterator alt = f.getBody().getAddresses(true);
                    while (alt.hasNext()) {
                        Address ea = alt.next();
                        for (Reference r : rm.getReferencesTo(ea)) {
                            if (r.getReferenceType().isCall() && !ea.equals(f.getEntryPoint())) println("  (mid) " + r.getFromAddress() + " -> " + ea + " in " + funcName(fm, r.getFromAddress()));
                        }
                    }
                }
                break;
            }
            case "calls": {
                for (Address a : addrs(args, 1)) {
                    Function f = fm.getFunctionContaining(a);
                    if (f == null) { println("// no function at " + a); continue; }
                    println("// direct calls in " + f.getName() + "@" + f.getEntryPoint());
                    InstructionIterator it = currentProgram.getListing().getInstructions(f.getBody(), true);
                    while (it.hasNext()) {
                        Instruction ins = it.next();
                        for (Reference r : ins.getReferencesFrom()) {
                            if (r.getReferenceType().isCall()) println("  " + ins.getAddress() + " " + ins + " -> " + funcName(fm, r.getToAddress()));
                        }
                    }
                }
                break;
            }
            case "vtable": {
                for (Address a : addrs(args, 1)) {
                    Function f = fm.getFunctionContaining(a);
                    if (f == null) { println("// no function at " + a); continue; }
                    println("// indirect calls in " + f.getName() + "@" + f.getEntryPoint());
                    InstructionIterator it = currentProgram.getListing().getInstructions(f.getBody(), true);
                    while (it.hasNext()) {
                        Instruction ins = it.next();
                        if (ins.getMnemonicString().equals("CALL") && ins.toString().contains("[") && ins.toString().contains("0x")) {
                            println("  " + ins.getAddress() + " " + ins);
                        }
                    }
                }
                break;
            }
            case "xrefs": {
                for (Address a : addrs(args, 1)) {
                    println("// refs to " + a + " (" + funcName(fm, a) + ")");
                    for (Reference r : rm.getReferencesTo(a)) {
                        println("  " + r.getFromAddress() + " " + r.getReferenceType() + " in " + funcName(fm, r.getFromAddress()));
                    }
                }
                break;
            }
            case "sym": {
                for (int i = 1; i < args.length; i++) {
                    SymbolIterator it = st.getSymbols(args[i]);
                    while (it.hasNext()) {
                        Symbol s = it.next();
                        println(args[i] + " = " + s.getAddress() + " (" + s.getSymbolType() + ")");
                    }
                }
                break;
            }
            default:
                println("unknown command " + cmd);
        }
    }
}
