.class public final enum Lj;
.super Ljava/lang/Enum;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"


# static fields
.field public static final enum a:Lj;

.field public static final enum b:Lj;

.field public static final enum c:Lj;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Lj;

    .line 2
    .line 3
    const-string v1, "COROUTINE_SUSPENDED"

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lj;->a:Lj;

    .line 10
    .line 11
    new-instance v0, Lj;

    .line 12
    .line 13
    const-string v1, "UNDECIDED"

    .line 14
    .line 15
    const/4 v2, 0x1

    .line 16
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 17
    .line 18
    .line 19
    sput-object v0, Lj;->b:Lj;

    .line 20
    .line 21
    new-instance v0, Lj;

    .line 22
    .line 23
    const-string v1, "RESUMED"

    .line 24
    .line 25
    const/4 v2, 0x2

    .line 26
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 27
    .line 28
    .line 29
    sput-object v0, Lj;->c:Lj;

    .line 30
    .line 31
    return-void
.end method
