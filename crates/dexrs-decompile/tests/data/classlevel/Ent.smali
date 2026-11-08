# Ent: the shape of mobywatel's con.i3 and of Kotlin's $ENTRIES after R8. <clinit> builds the
# values array with filled-new-array, stores it into the synthetic field `e` and passes it
# on to a helper whose result it stores into `g`. The fallback's <clinit> keeps that call,
# passing values() instead of the array local it drops.
.class public final enum Lt/Ent;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum a:Lt/Ent;
.field public static final enum b:Lt/Ent;
.field private static final synthetic e:[Lt/Ent;
.field private static final g:Ljava/lang/Object;

.method static constructor <clinit>()V
    .registers 5
    new-instance v0, Lt/Ent;
    const-string v1, "MRTD"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lt/Ent;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/Ent;->a:Lt/Ent;
    new-instance v1, Lt/Ent;
    const-string v2, "SSCD"
    const/4 v3, 0x1
    invoke-direct {v1, v2, v3}, Lt/Ent;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Ent;->b:Lt/Ent;
    filled-new-array {v0, v1}, [Lt/Ent;
    move-result-object v0
    sput-object v0, Lt/Ent;->e:[Lt/Ent;
    invoke-static {v0}, Lt/EntHelper;->a([Ljava/lang/Enum;)Ljava/lang/Object;
    move-result-object v0
    sput-object v0, Lt/Ent;->g:Ljava/lang/Object;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public static entries()Ljava/lang/Object;
    .registers 1
    sget-object v0, Lt/Ent;->g:Ljava/lang/Object;
    return-object v0
.end method
