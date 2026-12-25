// The second JVM Attach starts on Windows: `AttachFrom PID JAR` loads JAR as an agent into that running JVM. Needs the jdk.attach module.
package mchyper.launch;

import com.sun.tools.attach.VirtualMachine;

public final class AttachFrom {
    private AttachFrom() {}

    public static void main(String[] args) throws Exception {
        VirtualMachine vm = VirtualMachine.attach(args[0]);
        try {
            vm.loadAgent(args[1]);
        } finally {
            vm.detach();
        }
    }
}
