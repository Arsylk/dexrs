# Part of expr_shapes.dex: an enum with javac's <clinit> (constants A, B, C with ordinals
# 0, 1, 2) whose switches javac compiles through the map class User$1.

.class public final enum Lx/E;
.super Ljava/lang/Enum;
.source "E.java"

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lx/E;",
        ">;"
    }
.end annotation

.field private static final synthetic $VALUES:[Lx/E;
.field public static final enum A:Lx/E;
.field public static final enum B:Lx/E;
.field public static final enum C:Lx/E;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lx/E;
    const-string v1, "A"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lx/E;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lx/E;->A:Lx/E;
    new-instance v0, Lx/E;
    const-string v1, "B"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lx/E;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lx/E;->B:Lx/E;
    new-instance v0, Lx/E;
    const-string v1, "C"
    const/4 v2, 0x2
    invoke-direct {v0, v1, v2}, Lx/E;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lx/E;->C:Lx/E;
    const/4 v0, 0x3
    new-array v0, v0, [Lx/E;
    sget-object v1, Lx/E;->A:Lx/E;
    const/4 v2, 0x0
    aput-object v1, v0, v2
    sget-object v1, Lx/E;->B:Lx/E;
    const/4 v2, 0x1
    aput-object v1, v0, v2
    sget-object v1, Lx/E;->C:Lx/E;
    const/4 v2, 0x2
    aput-object v1, v0, v2
    sput-object v0, Lx/E;->$VALUES:[Lx/E;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public static values()[Lx/E;
    .registers 1
    sget-object v0, Lx/E;->$VALUES:[Lx/E;
    invoke-virtual {v0}, [Lx/E;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lx/E;
    return-object v0
.end method
