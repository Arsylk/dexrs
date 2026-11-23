.class public final enum La;
.super Ljava/lang/Enum;
.source "r8-map-id-6a08bc686d86b9e03fe82333fb5cc8bf09fed139df0c9950c3954d19c12a046f"


# static fields
.field public static final enum a:La;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, La;

    .line 2
    .line 3
    const-string v1, "SAT"

    .line 4
    .line 5
    const/4 v2, 0x5

    .line 6
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 7
    .line 8
    .line 9
    sput-object v0, La;->a:La;

    .line 10
    .line 11
    return-void
.end method
