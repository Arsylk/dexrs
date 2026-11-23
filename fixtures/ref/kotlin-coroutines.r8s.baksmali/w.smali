.class public final Lw;
.super Ljava/lang/Object;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"

# interfaces
.implements Ls0;
.implements Ls;


# static fields
.field public static final a:Lw;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 1
    new-instance v0, Lw;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    sput-object v0, Lw;->a:Lw;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final a(I)Ls0;
    .registers 2

    .line 1
    sget-object p0, Lw;->a:Lw;

    .line 2
    .line 3
    return-object p0
.end method

.method public final iterator()Ljava/util/Iterator;
    .registers 1

    .line 1
    sget-object p0, Lu;->a:Lu;

    .line 2
    .line 3
    return-object p0
.end method
