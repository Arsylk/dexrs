.class public final enum La;
.super Ljava/lang/Enum;
.source "r8-map-id-c6df8854fb33a1895df983e4ef6b2a192b8bc45d2938e8c3d98a8fde1f456a3a"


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
