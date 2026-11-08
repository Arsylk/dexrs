.class public Lr8/LGUser;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static name()Ljava/lang/String;
    .registers 1
    const-string v0, "lg"
    return-object v0
.end method

.method private static synthetic lambda$c$0()Ljava/lang/String;
    .registers 1
    const-string v0, "inlined"
    return-object v0
.end method

.method public static a()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/LG;
    const/4 v1, 0x0
    invoke-direct {v0, v1}, Lr8/LG;-><init>(B)V
    return-object v0
.end method

.method public static b()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Lr8/LGUser;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/LG;
    const/4 v1, 0x2
    invoke-direct {v0, v1}, Lr8/LG;-><init>(B)V
    return-object v0
.end method

.method public static c()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/LG;
    const/4 v1, 0x1
    invoke-direct {v0, v1}, Lr8/LG;-><init>(B)V
    return-object v0
.end method

.method public static d(I)Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/Object;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/LG2;
    invoke-direct {v0, p0}, Lr8/LG2;-><init>(I)V
    return-object v0
.end method
