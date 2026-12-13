import ghidra.app.script.GhidraScript;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import ghidra.app.cmd.function.CreateFunctionCmd;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
// args: hex addresses; creates functions where missing
public class MakeFuncs extends GhidraScript {
    public void run() throws Exception {
        int made = 0, existed = 0;
        for (String s : getScriptArgs()) {
            Address a = toAddr(Long.parseLong(s.replace("0x", ""), 16));
            Function f = currentProgram.getFunctionManager().getFunctionAt(a);
            if (f != null) { existed++; continue; }
            if (currentProgram.getFunctionManager().getFunctionContaining(a) != null) { existed++; continue; }
            DisassembleCommand dc = new DisassembleCommand(a, null, true);
            dc.applyTo(currentProgram, monitor);
            CreateFunctionCmd cmd = new CreateFunctionCmd(a);
            if (cmd.applyTo(currentProgram, monitor)) made++; else println("failed at " + a);
        }
        println("made " + made + ", existed " + existed);
    }
}
