.class public final enum Lr8/E18;
.super Ljava/lang/Enum;

# R8 inlined the constructor (every constant is created through Enum(String, int)) and removed
# the field of B, which <clinit> reads again after the constants' array (a map of the constants).

.field public static final enum A:Lr8/E18;
.field private static final synthetic c:[Lr8/E18;
.field public static final d:Ljava/util/ArrayList;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lr8/E18;
    const-string v1, "A"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/E18;->A:Lr8/E18;
    new-instance v3, Lr8/E18;
    const-string v1, "B"
    const/4 v2, 0x1
    invoke-direct {v3, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    filled-new-array {v0, v3}, [Lr8/E18;
    move-result-object v1
    sput-object v1, Lr8/E18;->c:[Lr8/E18;
    new-instance v1, Ljava/util/ArrayList;
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V
    sput-object v1, Lr8/E18;->d:Ljava/util/ArrayList;
    invoke-virtual {v1, v0}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z
    invoke-virtual {v1, v3}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z
    return-void
.end method
