// Dumps decompiled C for every non-thunk function.
// args: [outputPath] [maxSecondsPerFunction]
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.DecompileOptions;
import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.FunctionIterator;
import ghidra.program.model.listing.FunctionManager;

import java.io.BufferedWriter;
import java.io.FileWriter;
import java.io.PrintWriter;

public class DumpDecomp extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        String out = args.length > 0 ? args[0] : "/tmp/yure/decomp.c";
        int maxSec = args.length > 1 ? Integer.parseInt(args[1]) : 30;
        DecompInterface ifc = new DecompInterface();
        ifc.setOptions(new DecompileOptions());
        ifc.openProgram(currentProgram);
        FunctionManager fm = currentProgram.getFunctionManager();
        FunctionIterator it = fm.getFunctions(true);
        int n = 0, failed = 0;
        try (PrintWriter pw = new PrintWriter(new BufferedWriter(new FileWriter(out), 1 << 20))) {
            while (it.hasNext() && !monitor.isCancelled()) {
                Function f = it.next();
                if (f.isThunk()) continue;
                DecompileResults res = ifc.decompileFunction(f, maxSec, monitor);
                pw.println("// ===== FUNCTION " + f.getName() + " @ " + f.getEntryPoint()
                        + " size=" + f.getBody().getNumAddresses() + " =====");
                if (res != null && res.decompileCompleted()) {
                    pw.println(res.getDecompiledFunction().getC());
                } else {
                    failed++;
                    pw.println("// decompile failed: " + (res != null ? res.getErrorMessage() : "null"));
                }
                n++;
            }
            ifc.dispose();
            println("dumped " + n + " functions (" + failed + " failed) to " + out);
        }
    }
}
