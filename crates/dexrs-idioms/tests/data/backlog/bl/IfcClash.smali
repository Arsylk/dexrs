.class public interface abstract Lbl/IfcClash;
.super Ljava/lang/Object;

.field public static final A:Ljava/lang/String;

# The interface declares a method named as the first helper would be: the helper takes the
# next name.
.method static constructor <clinit>()V
    .registers 1
    const-string v0, "clash"
    invoke-static {v0}, Lbl/Log;->note(Ljava/lang/String;)V
    const-string v0, "k"
    sput-object v0, Lbl/IfcClash;->A:Ljava/lang/String;
    return-void
.end method

.method public static dexrs$clinit()Ljava/lang/String;
    .registers 1
    const-string v0, "declared"
    return-object v0
.end method
