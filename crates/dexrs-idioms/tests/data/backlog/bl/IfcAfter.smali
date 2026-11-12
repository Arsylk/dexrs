.class public interface abstract Lbl/IfcAfter;
.super Ljava/lang/Object;

.field public static final A:Ljava/lang/String;

# A call after the last store: PeekAfter.peekAfter() reads A, which the DEX stored first. In a helper
# it would run before A is assigned, so the interface keeps its fallback.
.method static constructor <clinit>()V
    .registers 1
    const-string v0, "x"
    invoke-static {v0}, Lbl/Log;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lbl/IfcAfter;->A:Ljava/lang/String;
    invoke-static {}, Lbl/PeekAfter;->peekAfter()V
    return-void
.end method
