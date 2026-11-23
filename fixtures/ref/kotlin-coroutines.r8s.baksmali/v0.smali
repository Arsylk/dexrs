.class public final Lv0;
.super Ljava/lang/Object;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"

# interfaces
.implements Ls0;


# instance fields
.field public final synthetic a:Lc0;


# direct methods
.method public constructor <init>(Lc0;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lv0;->a:Lc0;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final iterator()Ljava/util/Iterator;
    .registers 2

    .line 1
    new-instance v0, Lt0;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-object p0, p0, Lv0;->a:Lc0;

    .line 7
    .line 8
    check-cast p0, La;

    .line 9
    .line 10
    invoke-virtual {p0, v0, v0}, La;->g(Ljava/lang/Object;Lc;)Lc;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    iput-object p0, v0, Lt0;->d:Lc;

    .line 15
    .line 16
    return-object v0
.end method
