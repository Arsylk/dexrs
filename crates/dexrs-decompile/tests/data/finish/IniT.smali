# See Ini.smali: a class with a static initialiser.
.class public Lt/IniT;
.super Ljava/lang/Object;

.field public static X:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x1
    sput v0, Lt/IniT;->X:I
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
