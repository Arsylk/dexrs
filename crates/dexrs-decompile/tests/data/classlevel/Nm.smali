# Nm: an enum whose constant names an obfuscator decrypts at run time (a kikyps-protected
# app): the names are unknown, the ordinals, arguments and constructor are not.
.class public final enum Lt/Nm;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum LOW:Lt/Nm;
.field public static final enum HIGH:Lt/Nm;
.field private static final synthetic $VALUES:[Lt/Nm;
.field public final k:I

.method static constructor <clinit>()V
    .registers 6
    new-instance v0, Lt/Nm;
    const-string v1, "f00d"
    invoke-static {v1}, Lt/NmHelper;->s(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    const/4 v2, 0x0
    const/4 v3, 0x7
    invoke-direct {v0, v1, v2, v3}, Lt/Nm;-><init>(Ljava/lang/String;II)V
    sput-object v0, Lt/Nm;->LOW:Lt/Nm;
    new-instance v1, Lt/Nm;
    const-string v2, "beef"
    invoke-static {v2}, Lt/NmHelper;->s(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    const/4 v3, 0x1
    const/16 v4, 0x9
    invoke-direct {v1, v2, v3, v4}, Lt/Nm;-><init>(Ljava/lang/String;II)V
    sput-object v1, Lt/Nm;->HIGH:Lt/Nm;
    filled-new-array {v0, v1}, [Lt/Nm;
    move-result-object v0
    sput-object v0, Lt/Nm;->$VALUES:[Lt/Nm;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;II)V
    .registers 4
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput p3, p0, Lt/Nm;->k:I
    return-void
.end method
