.class public interface abstract Lbl/IfcBad;
.super Ljava/lang/Object;

.field public static final A:Ljava/lang/String;
.field public static final B:Ljava/lang/String;

# A statement between the stores reads a field of the interface: no helper.
.method static constructor <clinit>()V
    .registers 2
    const-string v0, "a"
    invoke-static {v0}, Lbl/Log;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lbl/IfcBad;->A:Ljava/lang/String;
    sget-object v0, Lbl/IfcBad;->A:Ljava/lang/String;
    invoke-static {v0}, Lbl/Log;->note(Ljava/lang/String;)V
    const-string v0, "b"
    invoke-static {v0}, Lbl/Log;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lbl/IfcBad;->B:Ljava/lang/String;
    return-void
.end method
