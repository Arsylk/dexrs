# The sources of classlevel.dex, assembled with smali 3.0.10:
#   java -cp "<jadx>/lib/*" com.android.tools.smali.smali.Main a -o ../classlevel.dex *.smali
# Ord: an enum whose DEX field order (by name: ALPHA, BETA, GAMMA) differs from its ordinals
# (GAMMA 0, ALPHA 1, BETA 2). <clinit> builds the constants out of ordinal order (which the
# enums pass rejects); the constructor takes the ordinal first and the name second; BETA is
# built through the constant body Ord$1; the values array carries R8's name `a`.
.class public enum Lt/Ord;
.super Ljava/lang/Enum;
.source "Ord.java"

.field public static final enum ALPHA:Lt/Ord;
.field public static final enum BETA:Lt/Ord;
.field public static final enum GAMMA:Lt/Ord;
.field private static final synthetic a:[Lt/Ord;

.method static constructor <clinit>()V
    .registers 6
    new-instance v0, Lt/Ord;
    const-string v1, "GAMMA"
    const/4 v2, 0x0
    invoke-direct {v0, v2, v1}, Lt/Ord;-><init>(ILjava/lang/String;)V
    sput-object v0, Lt/Ord;->GAMMA:Lt/Ord;
    new-instance v1, Lt/Ord$1;
    const-string v2, "BETA"
    const/4 v3, 0x2
    invoke-direct {v1, v2, v3}, Lt/Ord$1;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Ord;->BETA:Lt/Ord;
    new-instance v2, Lt/Ord;
    const-string v3, "ALPHA"
    const/4 v4, 0x1
    invoke-direct {v2, v4, v3}, Lt/Ord;-><init>(ILjava/lang/String;)V
    sput-object v2, Lt/Ord;->ALPHA:Lt/Ord;
    const/4 v3, 0x3
    new-array v3, v3, [Lt/Ord;
    const/4 v5, 0x0
    aput-object v0, v3, v5
    aput-object v2, v3, v4
    const/4 v5, 0x2
    aput-object v1, v3, v5
    sput-object v3, Lt/Ord;->a:[Lt/Ord;
    return-void
.end method

.method constructor <init>(ILjava/lang/String;)V
    .registers 3
    invoke-direct {p0, p2, p1}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public label()Ljava/lang/String;
    .registers 2
    const-string v0, "plain"
    return-object v0
.end method
