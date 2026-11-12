.class public interface abstract Lbl/IfcReg;
.super Ljava/lang/Object;

.field public static final A:Ljava/lang/String;
.field public static final B:Ljava/lang/String;

# d8 keeps A's value in a register for B's computation, with a call between the stores.
.method static constructor <clinit>()V
    .registers 3
    const-string v0, "r"
    invoke-static {v0}, Lbl/Log;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lbl/IfcReg;->A:Ljava/lang/String;
    const-string v1, "mid"
    invoke-static {v1}, Lbl/Log;->note(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/lang/String;->length()I
    move-result v1
    invoke-static {v1}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v1
    sput-object v1, Lbl/IfcReg;->B:Ljava/lang/String;
    return-void
.end method
