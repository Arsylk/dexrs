# Init-purity (DEOBF 4.2): Pure builds a Box (no <clinit>) in its <clinit>; Impure reads the
# clock; UsesImpure instantiates Impure; Api19 reads StandardCharsets.UTF_8 (API 19).
.class public final Lf/Pure;
.super Ljava/lang/Object;

.field static O:Lf/Box;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Lf/Box;
    invoke-direct {v0}, Lf/Box;-><init>()V
    sput-object v0, Lf/Pure;->O:Lf/Box;
    return-void
.end method
