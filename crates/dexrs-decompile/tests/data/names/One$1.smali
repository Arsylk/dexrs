.class final Ln/One$1;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Ln/One;->get()Ljava/lang/Runnable;
.end annotation
.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = null
.end annotation

.field public static final INSTANCE:Ln/One$1;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Ln/One$1;
    invoke-direct {v0}, Ln/One$1;-><init>()V
    sput-object v0, Ln/One$1;->INSTANCE:Ln/One$1;
    return-void
.end method

.method constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public run()V
    .registers 1
    return-void
.end method
