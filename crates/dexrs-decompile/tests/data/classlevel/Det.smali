# Det: R8 moved the constant bodies out of the enum and stripped their annotations (t/DetA and
# t/DetB have no InnerClass or EnclosingClass annotation), so they join its unit as ACC_ENUM
# subclasses of it (DECOMPILE §2, Units). <clinit> creates them; Java cannot
# create an enum class, so the fallback's <clinit> drops that creation too.
.class public abstract enum Lt/Det;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum a:Lt/Det;
.field public static final enum b:Lt/Det;
.field private static final synthetic c:[Lt/Det;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lt/DetA;
    invoke-direct {v0}, Lt/DetA;-><init>()V
    sput-object v0, Lt/Det;->a:Lt/Det;
    new-instance v1, Lt/DetB;
    invoke-direct {v1}, Lt/DetB;-><init>()V
    sput-object v1, Lt/Det;->b:Lt/Det;
    filled-new-array {v0, v1}, [Lt/Det;
    move-result-object v2
    sput-object v2, Lt/Det;->c:[Lt/Det;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public abstract k()I
.end method
