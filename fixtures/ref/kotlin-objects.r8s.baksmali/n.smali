.class public final Ln;
.super Lp;
.source "r8-map-id-a45d921e81728e4637b3abb5664c5405e72bdcffef70e2ab7e11ee69522300e1"


# static fields
.field public static final b:Ln;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Ln;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lp;-><init>(I)V

    .line 5
    .line 6
    .line 7
    sput-object v0, Ln;->b:Ln;

    .line 8
    .line 9
    return-void
.end method


# virtual methods
.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "Quit!"

    .line 2
    .line 3
    return-object p0
.end method
