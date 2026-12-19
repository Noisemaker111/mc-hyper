import com.google.gson.*;
import io.netty.buffer.Unpooled;
import java.nio.file.*;
import java.util.*;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.nbt.CompoundTag;

public class StockPlay {
    static RegistryFriendlyByteBuf buffer(byte[] bytes) {
        return new RegistryFriendlyByteBuf(Unpooled.wrappedBuffer(bytes),RegistryAccess.EMPTY);
    }
    static Object decode(Class<?> type, RegistryFriendlyByteBuf input) throws Exception {
        if (type.isRecord()) return ((StreamCodec)type.getField("STREAM_CODEC").get(null)).decode(input);
        return type.getMethod("fromBytes",RegistryFriendlyByteBuf.class).invoke(type.getConstructor().newInstance(),input);
    }
    public static void main(String[] args) throws Exception {
        var rows=JsonParser.parseString(Files.readString(Path.of(args[0]))).getAsJsonArray();
        var results=new JsonArray();
        var rust=args.length==2 ? JsonParser.parseString(Files.readString(Path.of(args[1]))).getAsJsonObject() : null;
        for(var entry:rows) {
            var row=entry.getAsJsonObject();
            var type=Class.forName(row.get("owner").getAsString().replace('/','.'));
            var id=row.get("id").getAsString();
            var input=new RegistryFriendlyByteBuf(Unpooled.buffer(),RegistryAccess.EMPTY);
            var fields=new JsonArray();
            for(var field:type.getDeclaredFields()) {
                if(java.lang.reflect.Modifier.isStatic(field.getModifiers())) continue;
                if(!field.getType().getName().equals("de.maxhenkel.pipez.Filter")) fields.add(field.getType().getName());
                switch(field.getType().getName()) {
                    case "boolean" -> input.writeBoolean(true);
                    case "int" -> input.writeInt(0x01020304);
                    case "java.util.UUID" -> input.writeUUID(new UUID(1234,-5678));
                    case "net.minecraft.core.BlockPos" -> input.writeBlockPos(new net.minecraft.core.BlockPos(-19,93,input.writerIndex()+8));
                    case "net.minecraft.core.Direction" -> input.writeVarInt(4);
                    case "net.minecraft.nbt.CompoundTag" -> {var tag=new CompoundTag();tag.putString("probe","marker");input.writeNbt(tag);}
                    case "de.maxhenkel.pipez.Filter" -> {}
                    default -> throw new AssertionError(field);
                }
            }
            byte[] wire=new byte[input.readableBytes()];
            input.getBytes(0,wire);
            var payload=(CustomPacketPayload)decode(type,input);
            if(input.isReadable() || !payload.type().id().toString().equals(id)) throw new AssertionError(id);
            boolean hasTag=false;
            int pos=0;
            for(var field:type.getDeclaredFields()) {
                if(java.lang.reflect.Modifier.isStatic(field.getModifiers())) continue;
                field.setAccessible(true);
                Object value=field.get(payload);
                switch(field.getType().getName()) {
                    case "boolean" -> {if(!Boolean.TRUE.equals(value)) throw new AssertionError(field);pos++;}
                    case "int" -> {if(!Integer.valueOf(0x01020304).equals(value))throw new AssertionError(field);}
                    case "java.util.UUID" -> {if(!new UUID(1234,-5678).equals(value))throw new AssertionError(field);}
                    case "net.minecraft.core.BlockPos" -> {if(!new net.minecraft.core.BlockPos(-19,93,pos+8).equals(value))throw new AssertionError(field);pos+=8;}
                    case "net.minecraft.core.Direction" -> {if(value!=net.minecraft.core.Direction.WEST)throw new AssertionError(field);pos++;}
                    case "net.minecraft.nbt.CompoundTag" -> {hasTag=true;if(!"marker".equals(((CompoundTag)value).getString("probe")))throw new AssertionError(field);}
                }
            }
            if(hasTag) {
                var filter = new de.maxhenkel.pipez.ItemFilter(new UUID(1234,-5678), null, null, false, null, false);
                var send = type.getConstructor(de.maxhenkel.pipez.Filter.class,int.class).newInstance(filter,0x01020304);
                var out=new RegistryFriendlyByteBuf(Unpooled.buffer(),RegistryAccess.EMPTY);
                type.getMethod("toBytes",RegistryFriendlyByteBuf.class).invoke(send,out);
                wire=io.netty.buffer.ByteBufUtil.getBytes(out);
                var received=decode(type,out);
                var tagField=type.getDeclaredField("filterTag");
                tagField.setAccessible(true);
                if(out.isReadable() || filter.toNbt().isEmpty() || !filter.toNbt().equals(tagField.get(received)))throw new AssertionError(id);
            } else {
                var out=new RegistryFriendlyByteBuf(Unpooled.buffer(),RegistryAccess.EMPTY);
                if(type.isRecord()) ((StreamCodec)type.getField("STREAM_CODEC").get(null)).encode(out,payload);
                else type.getMethod("toBytes",RegistryFriendlyByteBuf.class).invoke(payload,out);
                if(!Arrays.equals(wire,io.netty.buffer.ByteBufUtil.getBytes(out)))throw new AssertionError(id);
            }
            if(rust!=null) {
                var actual=HexFormat.of().parseHex(rust.get(id).getAsString());
                var receiver=buffer(actual);
                var fromRust=decode(type,receiver);
                var expected=decode(type,buffer(wire));
                if(receiver.isReadable())throw new AssertionError(id);
                for(var field:type.getDeclaredFields()) {
                    if(java.lang.reflect.Modifier.isStatic(field.getModifiers()))continue;
                    field.setAccessible(true);
                    if(!Objects.equals(field.get(expected),field.get(fromRust))) throw new AssertionError(id+" "+field);
                }
                if(!hasTag && !Arrays.equals(wire,actual)) throw new AssertionError(id);
            }
            var shortInput=buffer(Arrays.copyOf(wire,wire.length-1));
            try {decode(type,shortInput);throw new AssertionError("accepted truncation "+id);}
            catch(Exception e) { if (!(e instanceof IndexOutOfBoundsException || e.getCause() instanceof IndexOutOfBoundsException || e instanceof io.netty.handler.codec.DecoderException || e.getCause() instanceof io.netty.handler.codec.DecoderException)) throw e; }
            row.add("fields",fields);
            row.addProperty("hex",HexFormat.of().formatHex(wire));
            row.addProperty("stockReencoded",true);
            results.add(row);
        }
        Files.writeString(Path.of("play.json"),results.toString());
    }
}
