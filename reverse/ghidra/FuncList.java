import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import java.io.*;
public class FuncList extends GhidraScript {
    public void run() throws Exception {
        String out = getScriptArgs()[0];
        try (PrintWriter pw = new PrintWriter(new BufferedWriter(new FileWriter(out)))) {
            FunctionIterator it = currentProgram.getFunctionManager().getFunctions(true);
            while (it.hasNext()) {
                Function f = it.next();
                pw.println(f.getEntryPoint() + "\t" + f.getBody().getNumAddresses() + "\t" + f.getName() + (f.isThunk() ? "\tthunk" : ""));
            }
        }
        println("funcs written");
    }
}
