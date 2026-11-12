.class public interface abstract Lrv/I;
.super Ljava/lang/Object;

# R8 keeps an overloaded call with a null argument between the two stores: the statement
# moves into the helper of B, where `H.over(null)` would be ambiguous.
.field public static final A:Ljava/lang/String;
.field public static final B:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 2
    const-string v0, "a"
    invoke-static {v0}, Lrv/H;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lrv/I;->A:Ljava/lang/String;
    const/4 v1, 0x0
    invoke-static {v1}, Lrv/H;->over(Ljava/lang/String;)V
    const-string v0, "b"
    invoke-static {v0}, Lrv/H;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lrv/I;->B:Ljava/lang/String;
    return-void
.end method
